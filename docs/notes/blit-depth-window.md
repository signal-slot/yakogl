<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# glBlitFramebuffer depth: the window, and what is open

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

`src/gl/blit.rs` copies depth and stencil on the CPU, in one of two ways:

- **Planes the back end keeps** (PowerVR, V3D, Mali): a renderbuffer's or the
  window's plane is read through `backend::depth_resolve` and
  `stencil_resolve` and written through `ds_write`. The tables of the PowerVR,
  of the V3D 4.2 (`yakogl_backend_v3d`, Pi 4) and of the Mali (arch 10, and
  the arch 7 table `jm_table` makes of it) have all three entries
  (`pvr_backend_ds_write`, `v3d_ds_write`, `mali_ds_write` and the resolves
  beside them). There the stencil of level 0 of a 2D depth-stencil texture
  goes the same way (`texture_plane_id`).
- **The V3D 7.1** (`yakogl_backend_v3d71`, Pi 5, a `gpu-v3d71` build) keeps
  its planes too, but has `depth_resolve` only (`v3d71_depth_resolve`):
  `ds_write` and `stencil_resolve` are `None`.
- **Storage the library owns** (GC7000UL): every depth and stencil image,
  the window's included, is read and written through the texel hooks
  (`OwnedDepth`; `framebuffer::owned_read` / `owned_write`). The window's is
  the storage its EGL surface holds (`framebuffer::window_depth_place`), or
  storage the context made for a surface of its own or a lent one. The
  GC7000UL's table has no `depth_resolve`, `stencil_resolve` or `ds_write`.

The depth of a 2D, cube map or 2D array depth texture that is not in owned
storage is the R32F or Z24X8 texels the GL core holds (`depth_texels`).

**Status:** the window path of the design below is implemented in
`src/gl/blit.rs` (`DepthSource::Window` and `PlaneDst::Window` for a plane the
back end keeps, `DepthSource::Owned` and `PlaneDst::Owned` for owned storage;
the rows mirrored unless `GlContext::default_y_up`; host tests
`tests/es3_blit_ds_window.rs` and over the real tables
`tests/es3_blit_ds_window_pvr.rs`, `_v3d.rs` (the 4.2 table), `_gc.rs` and
`_mali.rs`). So on the PowerVR, V3D 4.2, GC7000UL and Mali the window is a
source and a destination of depth and stencil. Depth from a cube face or
array layer is read too.

On the V3D 7.1, as the code says, depth can be read from the window or a
renderbuffer into a depth texture. Refused there:

- depth into the window or a renderbuffer (no `ds_write`:
  `REFUSED_DEPTH_DST`);
- stencil from or into the window, a renderbuffer or a texture (no
  `stencil_resolve`: `REFUSED_STENCIL`). A call whose mask asks for a refused
  plane copies nothing, colour included.

Refused by `blit_framebuffer` itself, with `GL_INVALID_OPERATION`: the window
to the window (one image read and written, 4.3.3).

Also refused (`refuse_ds`):

- a multisampled window as the source where the back end keeps the plane
  (`window_ds_id` answers None for it). On the GC7000UL, as the code says,
  the owned storage is read one sample a pixel (`framebuffer::owned_read`);
- stencil into or out of a cube face, an array layer or another level than 0
  of a texture that is not in owned storage
  (`docs/notes/blit-depth-layers.md`);
- a destination plane the back end still holds no buffer for after the GL core
  tried to clear it (`clear_undrawn_dst`, `REFUSED_DS_UNHELD`).

The window's row order is still read from the code, not measured (the board
checks below).

## What the code says: window orientation per back end (read from the code, not measured)

Nothing here was measured as a window's depth row order, on a board or on the
host. Each finding is a hypothesis for the board checks under "Open".

**The GL core's side.** A window draw carries `GlesDraw::flip_y`
(`framebuffer::fb_flip_y`: the default framebuffer, unless it is a pbuffer,
`GlContext::default_y_up`). Its depth/stencil is `GlesDraw::ds_id = depth_id =
stencil_id = context::ds_window_id(target_gpu)`, an id made from the address
of the colour buffer the context is bound to (`resolve_ds_identity`,
`src/gl/draw.rs`; `context::ds_id_is_window` recognises such an id). The page
number of the address alone was not enough, because two small surfaces can lie
in one 4 KiB page and then had one id. It is one D24S8 object for both planes.
Where the back end keeps the plane, the id changes with every back buffer a
swap rebinds (three or four of them, `docs/notes/gc-tiled-window.md`). Where
the library owns the storage, the draw also carries it
(`GlesDraw::depth_owned_gpu`, from `framebuffer::window_depth_place`) and the
blit reads that storage, not an id. The colour blit mirrors on the same fact:
`default_image` sets `Image::flip = !c.default_y_up`
(`the_default_framebuffer_is_flipped_in_memory` in `src/gl/blit.rs`).
`ds_format(fb 0)` gives the window's depth image `target_w` x `target_h`.

| Back end | The window's depth/stencil | Row 0 in memory | Evidence (read from the code, not measured) |
| --- | --- | --- | --- |
| PowerVR (AM62P) | a `Backend::ds` slot keyed `DS_PACKED`, `id = ds_id`; packed D24S8 words, row-linear at the ZLS-tile-aligned width (`pvr_backend_depth_resolve`) | the top of the window | the frame's target is top-down for `flip_y` (`Backend::target_flip_y`); the ZLS buffer is addressed in the frame's own pixel order, so it follows the target. The read layout was measured for an FBO only (gl_test 169, the doc of `pvr_backend_depth_resolve`). |
| V3D 4.2 (Pi 4) | a `ZsBuf` whose `owners` are `[depth_id, stencil_id]`, UIF D24S8 read back with `v3d_tex_load_box` (`v3d_depth_resolve`) | the top of the window | the window's viewport carries the flip (`viewport` in `src/v3d/state.rs`: `scale[1]` negated, `translate[1] = target_h - translate[1]`), and gl_FragCoord's transform follows it. The doc of `v3d_depth_resolve` says "Row 0 is GL's y 0: an FBO is drawn without `flip_y`": the FBO half only. |
| V3D 7.1 (Pi 5) | a `ZsBuf71` kept per object id (the window's id), D24S8 UIF without XOR, read back with `v3d_load_tiled_image` (`rec::depth_resolve`, `src/v3d/table71.rs`) | the top of the window | the window's viewport carries the flip (`viewport_xform` in `src/v3d/draw71.rs`), and gl_FragCoord's transform follows it (`uniform71::Wpos::gl`). The doc of `rec::depth_resolve` says "row 0 at GL's y 0": true of an FBO, which is drawn without `flip_y`. |
| GC7000UL (i.MX8MP) | the owned storage of the surface, D24S8 words row-linear (`vivante::owned::window_depth_offset`) | the top of the window | `mirrors(flip_y)` (`src/vivante/backend.rs`) puts the flip in the viewport; the depth surface is addressed in the same pixel order. That it is row-linear was measured on the Armadillo-X2 (the doc of `window_depth_offset`); its row order was not. |
| Mali (NanoPC-T6; arch 7 shares the planes) | a `ZsBuf` keyed by `ds_id` (the window's id) and a `PlaneEntry` per object; linear D24S8 (`mali_depth_resolve`) | the top of the window | the frame builder draws a window (top-down) target with the flipped viewport (`frame::DrawCall::flip_y`, set from `d.flip_y`; on arch 7, `src/mali/jm/draw.rs`); the doc of `mali_depth_resolve` says "The frame renders a texture target unflipped, so buffer row `y` is texel row `y`", the FBO half only. `frame_flip_tests.rs` compares no depth. |

All of them read the same way: the window is stored top-down, so memory row `r`
of its plane is GL row `target_h - 1 - r`. Two caveats, also from the code:

- A pbuffer (`default_y_up`) is drawn y-up; its depth is in GL order and needs
  no mirror. The mirror follows `!c.default_y_up`, as the colour blit's does.
- `eglSwapBuffers` leaves the ancillary buffers undefined. The V3D 4.2 drops
  the window's depth to `Untouched` (`v3d_surface_swapped`). The V3D 7.1 does
  too (`v3d71_surface_swapped`, `rec::surface_swapped`): at once, or, with
  draws of that surface still queued, after their jobs. The PowerVR, when the
  swap finds the frame of that surface still open, does not store its depth and
  stencil (`pvr_backend_surface_swapped`). The GC7000UL and the Mali have no
  `surface_swapped` entry. On the back ends that keep the plane, a window depth
  blit reads what is held under the id of the buffer the context is bound to
  now; a plane held for no id answers 1 ("holds nothing").

### Which id and entry the window needs

This table is for the back ends that keep the plane. The GC7000UL needs no id
and none of these entries: its window goes through the texel hooks
(`owned_depth`).

| Need | Window | The back ends |
| --- | --- | --- |
| read depth | `backend::depth_resolve(id, ..)` with `id = context::ds_window_id(default_surface.gpu)` (`window_ds_id`), `w = target_w`, `h = target_h` | PowerVR (`b.ds` by `owners[DEPTH] == id`), V3D 4.2 (`owners[0] == id`: a `Cleared` buffer gives its value, a `Stored` one is read), V3D 7.1 (the kept buffer of `id`, the same two histories; it keeps no 4x buffer, `max_samples` 0), Mali (`planes` by id). The PowerVR's and the V3D 4.2's resolves also read a 4x buffer, one sample a pixel (`ds_sample0`, `zs_msaa_sample0`), which multisampled renderbuffers use; the GL core does not ask them for a multisampled window. |
| read stencil | `backend::stencil_resolve(id, ..)`, same id (one object for both planes) | `pvr_backend_stencil_resolve`, `v3d_stencil_resolve` (4.2), `mali_stencil_resolve`; the V3D 7.1 has none |
| write depth or stencil | `backend::ds_write(id, plane, src, x, y, w, h, pitch)`, same id | `pvr_backend_ds_write` finds the window's buffer by the same `owners` lookup, `v3d_ds_write` by `zs_plane_buf` (the same `owners`), `mali_ds_write` by the plane's id. The PowerVR and V3D 4.2 answer -ENOTSUP for a 4x buffer. The V3D 7.1 has no `ds_write`. |

No new handle is needed: the GL core builds the id itself. The draw path and
the blit both call `context::ds_window_id` (`src/gl/context.rs`), which keeps
the two from drifting.

## Design: the window in `depth_source` and `copy_depth`

This is how the code does it for a plane the back end keeps. Steps 3 to 5
need `ds_write` or `stencil_resolve`, which the V3D 7.1 has not: there only
the read of the window's depth (steps 1 and 2) runs.

1. `DepthSource::Window { id }` and `PlaneDst::Window { id, w, h }` stand beside
   the renderbuffer variants. `depth_source` and `blit_framebuffer` choose them
   for the window (`r.att.type_ == GL_NONE`) when `owned_depth` finds no owned
   storage and `window_ds_id` gives an id; a destination is gated by
   `backend::can_ds_write()`.
2. `copy_depth` reads the source plane as for a renderbuffer (`read_plane` into
   a zeroed scratch) and, when `!c.default_y_up`, reverses the rows of the
   scratch (`mirror_rows`), so the copy loop indexes GL rows on both sides.
3. A window destination is read whole into its scratch, mirrored to GL order,
   written by the loop, mirrored back, and the cut rectangle written with
   `ds_write` at the memory rows `target_h - (y + h) .. target_h - y`.
4. `dst_writable` probes the window as it does a renderbuffer (`ds_write` of an
   empty rectangle answering 0). A destination that fails the probe is first
   cleared (`clear_undrawn_dst`); one that still fails is
   `REFUSED_DS_UNHELD`. A source that answers 1 ("holds nothing") is no error,
   and the destination stays.
5. Stencil through the window follows the same rules with `stencil_resolve`.
   The depth-format match treats the window as D24S8 (`ds_format`).
6. The mirror is the GL core's decision, not the back end's: all back ends draw
   the window with `flip_y` and, as far as the code says, store it top-down.

Owned storage takes the same mirror through `OwnedDepth::flip`
(`owned_depth_read`, `copy_depth`).

### Is a `YakoglBackend` flag needed?

There is none. Not needed if the board checks answer "top-down": the mirror is
a function of `default_y_up`, like the colour blit's. A flag is needed only if
a check finds a back end that keeps the window bottom-up (or depth and stencil
in different orders). Then it is a field of `YakoglBackend`, for example
`window_ds_top_down: bool` (true: reverse the rows; false: do not), read
through a `backend::` accessor like `can_ds_write`; find every struct literal
of `YakoglBackend` on the latest main when it is added (CLAUDE.md, "Two green
pull requests, red main").

## Open: four single-case board checks (issue texts)

Each is one gl_test case (the next free number; `driver/tools/pvrlab/gl_test.c`
and the per-board mains are plan #368's, so writing the case is the issue's
work, not this note's). The case does the same thing twice. It draws a depth
ramp with the same GL calls, once into the window and once into an FBO with a
D24S8 renderbuffer of the window's size: a quad that covers the target,
`glDepthRange(0, 1)`, the depth test on with `GL_ALWAYS`, and a vertex z equal
to the NDC y, so that the depth at GL row `y` is `(y + 0.5) / H` and no two
rows agree. Then it calls the back end's `depth_resolve` for each plane (the
FBO's object id; the window's `context::ds_window_id` of its colour buffer)
before any swap, and prints the depth at memory rows 0 and `H - 1` and whether
the plane is monotonic. The verdict line is `WINDOWDEPTH <backend> fbo_row0=<f>
win_row0=<f> order=top-down|bottom-up|none`. `fbo_row0` is about `0.5 / H`.
The expected line for the design above is `order=top-down` with `win_row0`
about `1 - 0.5 / H`; `bottom-up` means the window is stored like the FBO and
the mirror must not be applied; `none` (a plane answered 1 or an error) is not
a pass. One GL client on the board, the board idle first, an image from a
commit on origin/main (tools/cts/README.md, "Board rules for every run"). The
board is chosen by connected (`target:<kind>`); no address, port or credential
belongs in the issue.

**Issue 1: AM62P PowerVR: single-case check of the window's depth row order**

> glBlitFramebuffer depth from or into the window (docs/notes/blit-depth-window.md)
> needs to know which way up the PowerVR keeps the window's depth. Read from the
> code, not measured: top-down (`Backend::target_flip_y`), row 0 = the top of
> the window.
>
> Case: the depth-ramp case above on `target:am62p`, built with
> `tools/cts/common-images.sh --cases <n> am62p ...`. It draws the ramp into the
> window and into a D24S8 FBO, reads both through `pvr_backend_depth_resolve`
> (its layout was measured for the FBO on 2026-10-01, case 169) and prints
> `WINDOWDEPTH powervr fbo_row0=<f> win_row0=<f> order=<...>`.
> Expected: `order=top-down`, `fbo_row0` about 0.5/H, `win_row0` about
> 1 - 0.5/H, both planes monotonic. Also read the window plane after
> `eglSwapBuffers` of a newly drawn ramp that was not read first (the swap must
> find the frame open): expected answer 1.
> Result: the verdict line and the image's commit, in this issue and in
> docs/notes/blit-depth-window.md. If `bottom-up`, the PowerVR needs the
> `window_ds_top_down = false` flag.

**Issue 2: Pi 4 V3D: single-case check of the window's depth row order**

> The same question for the V3D 4.2. Read from the code, not measured: top-down
> (the viewport carries the flip, `viewport` in `src/v3d/state.rs`).
> `v3d_depth_resolve` reads the window's `ZsBuf` (`owners[0] == id`): the level
> when it is `Stored` (a submitted job stored its depth), the clear value when
> it is `Cleared`, and answers 1 otherwise; a swap drops it to `Untouched`.
>
> Case: the depth-ramp case on `target:pi4`, read before the swap (the GL core
> submits and waits first), `WINDOWDEPTH v3d fbo_row0=<f> win_row0=<f>
> order=<...>`. Expected: `order=top-down`. A `none` on a window that was drawn
> means the job did not store the window's depth: say so in the issue and name
> what made it store (the stored plane is the input of the blit design). The
> FBO half equals the ramp gl_test 169 expects on this board (the doc of
> `v3d_depth_resolve` says the readback is unmeasured until 169 runs there).

**Issue 3: i.MX8MP GC7000UL: single-case check of the window's depth row order**

> The same question for the GC7000UL, whose window depth is storage the library
> owns (`framebuffer::window_depth_place`) and has no `depth_resolve`. Read from
> the code, not measured: top-down (`mirrors(flip_y)` mirrors in the viewport,
> the depth surface is not reversed); the words are row-linear
> (`vivante::owned::window_depth_offset`, measured on the Armadillo-X2).
>
> Case: the depth ramp drawn into the window, on the Armadillo-X2
> (`target:x2`, the same GC7000UL), and the window's depth storage read
> row-linear before any swap, after the GPU is idle; print
> `WINDOWDEPTH vivante fbo_row0=<f> win_row0=<f> order=<...>`, with the FBO's
> value read through the texel hooks. Expected: `order=top-down`.

**Issue 4: NanoPC-T6 Mali: single-case check of the window's depth row order**

> The same question for the Mali (Valhall). Read from the code, not measured:
> top-down (the frame builder's flipped viewport for a window,
> `frame::DrawCall::flip_y`); `mali_depth_resolve` reads the window's linear
> D24S8 `ZsBuf` through its `PlaneEntry`.
>
> Case: the depth-ramp case on `target:nanopc-t6`, `WINDOWDEPTH mali
> fbo_row0=<f> win_row0=<f> order=<...>`. Expected: `order=top-down`, with
> `fbo_row0` about 0.5/H (Mesa's case-169 reference has "row 0 holding GL's
> bottom row" for the FBO).

## Why this is not finished here

The window row order above is read from the code and no board has run the four
checks (the work had no board and the plan owns none). None of the four is for
the V3D 7.1. What remains: the four checks and the same question on the Pi 5,
the `ds_write` and `stencil_resolve` entries of the V3D 7.1, stencil into or
out of a cube face, an array layer or another level of a texture that is not
in owned storage (`docs/notes/blit-depth-layers.md`), a multisampled window as
a source on the back ends that keep the plane, and a `YakoglBackend` flag only
if a check disagrees with the design. How many dEQP-GLES3 cases reached each
refusal was measured, before the later lifts, in the next section.

## Which mustpass cases reach each refusal (HOST-ONLY, measured at `984a35e3`)

HOST-ONLY: the library runs on the Linux OSAL, which keeps the command stream
and never executes it, so this counts only the cases whose log carries a
refusal line (an API verdict). It says nothing about a picture, a case's
Pass or Fail, or whether a lifted blit would then match; a render verdict from
this run must never be quoted (`tools/cts/README.md` 2b).

This section is a record of the commit it names. Its causes, line of reasoning
and table describe the code then, not today's; what is refused today is listed
under "Status" above. It was not run again.

**How.** `tools/cts/host-deqp-run.sh` (not edited), `MODULE=gles3 CHUNK=1`, so
every chunk is one case and the refusal line in its own `c_NNN.out` belongs to
that case, once per GPU (`GPU=powervr`, `GPU=v3d`, `GPU=vivante`). The CTS
tree is VK-GL-CTS `93bca01` with `cts-yakogl-target.patch`'s three files and
`external/fetch_sources.py`. Commit measured: `984a35e3`. The causes are the
four log lines of `refuse_ds` (`src/gl/blit.rs`, said once per
process), matched by their text: `REFUSED_STENCIL`, `REFUSED_DEPTH_DST`,
`REFUSED_DEPTH_SRC`, `REFUSED_DS_UNHELD`; the file then defined no other
`REFUSED_*` (it has `REFUSED_INT_COLOUR` too today).

**Case set run: 2,366 of the 42,810 mustpass cases**, every one began on every
GPU. They are the groups the mustpass names reach `glBlitFramebuffer` in
(`grep -i blit tools/cts/gles3-mustpass.txt`: `fbo.blit` 610, `fbo.color` 72,
`fbo.invalidate` 16, `fragment_ops.scissor` 3, `negative_api.buffer` 2), taken
whole: `dEQP-GLES3.functional.fbo.*` (2,028: api 20, blit 610, color 302,
completeness 560, depth 15, invalidate 131, msaa 70, multiview 3, render 308,
stencil 9), `negative_api.*` (312) and `fragment_ops.scissor*` (26). The
other 40,444 cases were not run; none of their names mentions a blit. (The
script's `split -a 3` allows 1,000 chunks, so `fbo.*` ran as ten sub-groups of
at most 610 cases.)

| Cause | PowerVR | V3D | GC7000UL (vivante) |
| --- | ---: | ---: | ---: |
| `REFUSED_DEPTH_SRC` (depth from a cube face, array layer, multisampled window, or a back end without `depth_resolve`) | 0 | 0 | **0** |
| `REFUSED_DEPTH_DST` | 0 | 0 | 16 |
| `REFUSED_STENCIL` | 0 | 0 | 12 |
| `REFUSED_DS_UNHELD` | 0 | 0 | 0 |
| distinct cases refused | 0 | 0 | 22 |

Before (earlier agents' reports, not in the tree): GPU=vivante at `a1257a1d`:
`REFUSED_DEPTH_DST` 16, `REFUSED_STENCIL` 12, `REFUSED_DEPTH_SRC` 0,
`REFUSED_DS_UNHELD` 0, 22 distinct cases. GPU=powervr: only the six
`fbo.invalidate.*.unbind_blit_*` cases, refused as window destinations. GPU=v3d
after `v3d-ds-write`: 0 in `fbo.blit.*`, 6 in the invalidate window cases.
The V3D of this section is the 4.2 table (`GPU=v3d`); the 7.1 table was not
run.

**The difference, explained.** The GC7000UL is unchanged: 16, 12, 0, 0, the
same 22 cases. The PowerVR and V3D went from 6 to 0: `gl-ds-window` lifted
the window destination (`PlaneDst::Window`), and those six cases were exactly
the window-destination ones, so no mustpass case reached a refusal there then.
Whether they pass the image compare is not known here (a host read-back is
black).

**GC7000UL, by name (22 distinct cases).**

| Group | Cases | Causes |
| --- | --- | --- |
| `fbo.blit.depth_stencil`, renderbuffer to renderbuffer: `depth24_stencil8_{basic,scale}`, `depth32f_stencil8_{basic,scale}` | 4 | DEPTH_DST and STENCIL |
| the same, `depth24_stencil8_depth_only`, `depth32f_stencil8_depth_only`, `depth_component{16,24,32f}_{basic,scale}` | 8 | DEPTH_DST |
| the same, `depth24_stencil8_stencil_only`, `depth32f_stencil8_stencil_only`, `stencil_index8_{basic,scale}` | 4 | STENCIL |
| `fbo.invalidate.{sub,whole}.unbind_blit_{color,depth,stencil}`, into the window | 6 | `_color`: DEPTH_DST and STENCIL; `_depth`: STENCIL; `_stencil`: DEPTH_DST |

The first three rows are 16 renderbuffer-to-renderbuffer cases; the other six
blit into the window. Of the 16 `REFUSED_DEPTH_DST` cases 4 are window blits
and 12 renderbuffer blits; of the 12 `REFUSED_STENCIL` cases 4 are window
blits and 8 renderbuffer blits. Since then the GC7000UL copies all of them
through its owned storage (`OwnedDepth`), not through `ds_write` and
`stencil_resolve` entries.

**What the counts say about the three source cases.** `REFUSED_DEPTH_SRC` was
0 on all three back ends, and no case that ran blits depth out of a cube face,
an array layer or a stencil into or out of a texture (no `REFUSED_*` line names
them; the six `fbo.api` cube-face depth attachments only attach). So the lifts
for a cube face or array layer depth and for stencil through a texture are
GL-completeness work the mustpass does not reach by these names. The Mali has
no host dEQP back end (`GPU=` takes vivante, powervr, v3d and v3d71), so it has
no count.
