<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# EGL: a frame that renders into a texture stays open across eglMakeCurrent (design)

A design study, written 2026-12-23 for issue #31691. Sections 1 to 5 are the
study as it was written, before any code. The PowerVR part (steps 1 to 4 of
section 5) was built on 2026-12-26 behind a switch that is off by default,
`egl_set_open_frame_parks`; section 6 says what was built, where it differs
from sections 4 and 5, and how each case the study left open was decided.
Nothing has run on a board: step 5 is still to do.
`eglMakeCurrent` submits the frame of the context it leaves. An application
that draws a page into a texture with one context, shows it with another
context of the same share group, and switches in the middle of the page pays
one more kick a page frame for each switch. This note says where each back
end keeps its open frame, who depends on a finished frame today and how they
find it, what an open frame holds, and the design chosen: the PowerVR back
end sets one texture frame aside ("parks" it) at the switch and submits it
when something depends on it. Window frames keep today's behaviour.

Every line number is of the tree this note was written on (main at
`67965b886`). Mesa is 26.2.1; the files named under "Mesa" are not all in
`third_party/` (it has no gallium driver source), they were read in the
full 26.2.1 tree the gate hosts keep for the etnaviv and panfrost
references.

## The cost

Measured on the AM62P (PowerVR): almost every page frame takes two kicks
instead of one, which costs TA time and, more, 3D time in every frame (the
figures belong to issue #31691). The second kick
is not only a second submit: the page's frame began again without a clear,
so its first object is a full-target quad that loads the colour the first
kick stored (`frame_loads_color`, `src/pvr/backend.rs:2013`), and both kicks
store the whole target.

The switch flushes here, `src/gl/egl.rs:2114-2128`:

```
if e.cur_ctx.is_some() {
    flush_pending_clear();
    backend::flush();
}
```

The comment above it (`egl.rs:2115-2125`) records why it no longer waits:
kicks run in submission order, and a texture's render kick is kept per share
group. That removed the wait. This note is about the submit.

## 1. Where the open frame lives

No back end has a frame per context or per render target. Each keeps one
open frame (or one stream) in a process-wide static, and its identity is the
render target, never the context.

### PowerVR (`src/pvr/backend.rs`)

- One state for the process: `static PVR: Global<Pvr>` (`:2999`), with the
  one `Backend` in it (`:2990-2994`). `Global` is a plain static cell, safe
  because one thread makes every call (`src/core/util.rs:43-46`).
- The open frame is not a struct. It is the fields of `Backend` from
  `/* current frame */` on (`:2045`): `frame_open`, `ndraws`, the target
  (`target_gpu`, size, pitch, format, `targets`, `num_targets`, `samples`),
  the clear values, the depth/stencil buffers of the frame (`frame_ds`,
  `frame_s`, `frame_zs`, `frame_clr`, `frame_wrote`), the table cursors
  (`ndbias`, `nscissor`, `vdm_dw`, `term_gpu`), the queries it counts
  (`vis_frame`, `:2163`); and, further up, `frame_cleared`,
  `frame_loads_color`, `frame_quads`, `frame_swapped`, `swap_drops_zs`,
  `frame_clip`, `frame_pitch`, `frame_gamma`, and the caches of what the
  frame uploaded (`pds_seen` `:1852`, `kick_once`, `coeff_once`,
  `varying_pairs`).
- Its memory is a frame set (`FrameSet`, `:1822-1840`): a PDS arena, a
  GENERAL arena, the VDM stream, the depth-bias and scissor tables, the
  background and end-of-tile PDS page, the clear colour. There are up to
  four (`PVR_BACKEND_FRAME_SETS`, `:277`); `Backend::sets` holds them
  (`:1881`), and the fields the recording code writes are copies of the
  active set (`frame_set_activate`, `:3055-3072`). A frame takes the next
  set when it begins, after a wait for the kick that last used it
  (`frame_begin_with`, `:7397-7401`).
- A frame begins in the draw that finds none open (`draw_one`, `:8740-8741`)
  and ends in `flush` (`:11690`), which returns at once when no frame is
  open (`:11694-11696`), builds the kick, submits it (`:12314`) and records
  the fence in the set and in `last_fence` (`:12327-12328`).
- A draw that cannot join the open frame submits it first: `draw_one`
  (`:8700-8704`) asks `frame_ends_here` (`:8123-8163`), which compares the
  colour target, its size, pitch and sample count, the attachment list, and
  the depth/stencil identity. So a draw into another target always ends the
  frame, whichever context made it.
- Kick numbers are fence numbers. `pvr_backend_kick_id` is
  `last_fence + 1`, "the kick being recorded" (`:12578-12583`);
  `pvr_backend_kick_pending` is `id > completed fence` (`:12757-12762`);
  `pvr_backend_wait_kick` finds the fence by its distance from `last_fence`
  and submits the open frame when the number is the one being recorded
  (`:12495-12514`). The comment there says it: "Every GL context submits
  through this one backend state, so the ids are one sequence".
- What is tied to the current context:
  - `b.kick.ctx = crate::gl::context::current_id()` in `flush`
    (`:11996-11999`). Its comment states the assumption this design
    removes: "the frame is the current context's: a switch flushes the
    frame of the context it leaves". The field is for the HWPerf drain only
    (`driver/src/pvr_render.h:193-194`).
  - `frame_begin_with` asks the GL core which channels each attachment
    lacks, by address, through the current context's bound framebuffer
    (`:7313-7326`, `src/gl/framebuffer.rs:1522`). It is read once, when the
    frame opens.
  - Nothing else. `GlesDraw` carries no context. (The one other call into
    the GL core, a 3D texture copy's view at `:7784`, is looked up by
    address, not by context.)

State that outlives a frame and is keyed by object, not by context: the
depth/stencil buffers (`ds`, `:2085`, 32 slots, `src/core/ds_retention.rs:51`),
the sample stores of 4x targets (`ms`, `:2026`), the query result areas.

### The GL core's own per-context and per-group state

- The pending clear is per context slot (`PENDING`, `PARKED`,
  `src/gl/draw.rs:123`, `:130`); the switch emits it into the back end
  (`egl.rs:2126`).
- The stamps a draw takes are one journal for the process (`DRAW_STAMPS`,
  `draw.rs:704`), open only inside one draw call.
- `LOSS_SEEN` is per context (`framebuffer.rs:137`); queries are per
  context (`src/gl/es3.rs:294`); a window's `swap_kick` and `frame_kick`
  are per surface (`egl.rs:222-226`).
- `TARGET_USE` and `DEPTH_TARGET` are per share group (section 2).
- The limits: 2 contexts and 2 share groups by default
  (`src/gl/context.rs:42`, `:57`).

### V3D 4.2, V3D 7.1, Mali, GC7000 in brief

- V3D 4.2: `static G: Global<V3dState>` (`src/v3d/backend.rs:1600`), one
  open job `j: Job` (`:1263`). A draw into another target flushes it
  (`:7306`). Two arena sets (`:1244-1245`), at most two jobs submitted
  (`:1251`, `:1255`). `v3d_kick_id` is the submitted count plus one
  (`:7538`, `:3761`).
- V3D 7.1: `static G: Global<State>` (`src/v3d/table71.rs:635`),
  `open: Option<Open>` (`:536`), one job in flight (`:538`). A change of
  frame or depth/stencil keys flushes (`:2404`). It already has one
  dependency check of the kind this design needs: a draw that samples a
  texture whose render kick is queued or in flight flushes first
  (`renders_sampled`, `:2338`, `:2422`).
- Mali: `static STATE: Global<MaliState>` (`src/mali/backend.rs:999`),
  `open: Option<OpenFrame>` (`:944`, `:535`), two slots (`SLOTS`, `:410`).
  A change of `TargetKey` ends the frame (`:3921`). `mali_kick_id` is the
  count plus one (`:4145`, `:3623`).
- GC7000: `static G: Global<GcState>` (`src/vivante/backend.rs:282`), four
  streams (`GC_FRAMES`, `:91`, `:110`), one recording (`:113`). It is not a
  tile renderer: draws are appended to one stream in GL order, and a target
  change stays in the stream behind a boundary
  (`:4857-4870`, `emit_target_boundary`); a kick is the submit of the
  stream (`:3503-3504`).

None of the four reads the current context or a share group.

## 2. Who must see a finished frame, and how it finds it today

Two facts carry almost every case today:

1. There is one open frame, and any draw into another target submits it
   (`frame_ends_here`). So a frame is never open while another frame is
   recorded.
2. Kicks run in submission order, and a kick number is ordered: "pending"
   is one comparison with the completed fence.

`TARGET_USE` is the only record of "who rendered into this texture".

### `framebuffer::TARGET_USE`

`static TARGET_USE: Global<[[u32; MAX_TEXTURES]; MAX_SHARE_GROUPS]>`
(`src/gl/framebuffer.rs:116`): one kick number per share group and texture
slot, 0 for "never rendered into". The row is the context's group
(`marks_row`, `:165-167`).

- Written: when a draw resolves a texture as a colour or depth target
  (`stamp_target_use`, `:238-244`, with the kick being recorded), and again
  when the back end has recorded the draw, with the kick that holds it
  (`restamp_draw`, `src/gl/draw.rs:784-791`). The second write exists
  because a draw into another target ends the frame it was stamped for.
- Moved with an orphan (`orphan_moved`, `:1990-2012`), cleared when the
  texture is freed (`clear_target_mark`, `:2036-2046`) and when a share
  group slot starts again (`reset_target_marks`, `:153-161`).
- Read by `texture_target_use` (`:314-318`). Its readers:
  - a draw that samples the texture copies it into the bind
    (`draw.rs:5569`, `:5637`; `GlesTextureBind::target_kick`,
    `src/core/backend.rs:1175`), where the GC7000's tiled copy and the Mali
    read it; the PowerVR's native cube and 2D array copies submit and wait
    by it (`draw.rs:5679-5680`, `:5719-5720`);
  - the depth resolve waits for that kick (`resolve_depth`,
    `src/gl/texture.rs:795-811`), and a draw that samples a rendered depth
    texture submits it (`depth_for_draw`, `texture.rs:937-957`);
  - every CPU write of the texels (`settle_texture`,
    `texture.rs:1014-1034`);
  - the storage decisions (`note_target_use`, `texture.rs:2527-2531`);
  - transform feedback's read of a texture (`src/gl/tf_capture.rs:1495-1496`).

It is per share group so that a context sees the render another context of
its group made (`framebuffer.rs:109-115`).

### Each dependent

| Dependent | How it finds the frame today |
| --- | --- |
| A draw that samples a colour render target (PowerVR) | It does not look. The texture unit reads the storage; the sampling draw is into another target, so `frame_ends_here` already submitted the render, and kick order does the rest (`pvr/backend.rs:12323-12326`). `TARGET_USE` is not consulted for a plain 2D colour texture. |
| A draw that samples a rendered depth texture | `depth_for_draw`: submits the kick named by `TARGET_USE` when it is pending (`texture.rs:950`), or resolves on the CPU after `wait_kick` (`texture.rs:809-811`). |
| glReadPixels, glCopyTexImage2D, glCopyTexSubImage2D | `read_pixels_sync` (`framebuffer.rs:3627`; the copies at `texture.rs:2932`) calls `gpu_idle_for_cpu`: the pending clear, `backend::flush()`, `backend::finish()` (`framebuffer.rs:3686-3690`). Everything, not one kick. |
| glBlitFramebuffer | The same `gpu_idle_for_cpu` (`src/gl/blit.rs:1131`, `:1498`). |
| glTexImage2D, glTexSubImage2D and the other CPU writes | `settle_texture`: when the render kick or a sampling kick is pending, `flush()` then `finish()` (`texture.rs:1029-1031`). A respecified texture takes new storage while a kick uses the old (`storage_made_anew`, `texture.rs:2315-2323`). |
| glGenerateMipmap | The pending clear into the texture goes out (`texture.rs:5199`), then `backend::generate_mipmap` (`:5206`). The PowerVR records each level as a frame of its own through `draw_one`, so the target change submits the frame that rendered level 0 first (`pvr/backend.rs:9067`, `:9153`); nothing is waited for. |
| glFlush | Pending clear, `backend::flush()` (`src/gl/state.rs:1559-1565`). |
| glFinish, eglWaitGL, eglWaitClient | Pending clear, `flush()`, `finish()` (`state.rs:1547-1556`, `egl.rs:2538-2546`). |
| glFenceSync, eglCreateSync | `flush()`, then the sync keeps `kick_id() - 1`, "the last kick submitted" (`es3.rs:1101-1106`, `egl.rs:2593-2598`). |
| glClientWaitSync, eglClientWaitSync, glGetSync | `kick_pending` of that number; the wait is `wait_kick` or a finish (`es3.rs:1149-1160`, `egl.rs:689`, `:2647`). |
| A query result | `submitted_kick`: if the query's kick is still `kick_id()`, flush (`es3.rs:347-352`). |
| eglSwapBuffers | `surface_swapped` for a window (`egl.rs:2411-2413`), `backend::flush()` (`:2435`), then a wait for this window's previous frame by `swap_kick` (`:2462-2469`); the new `swap_kick` is `kick_id() - 1` (`:2478`). The flush submits whatever is open, of any context. |
| Deleting a texture | `free_texture` tells the back end the depth is gone and releases the storage (`texture.rs:5971-5978`); `release_storage_with` calls `texture_released` and frees (`context.rs:2144-2157`). The free is deferred by the OSAL (section 3). The PowerVR submits the open frame when its depth/stencil object goes (`pvr_backend_attachment_gone`, `pvr/backend.rs:6832-6838`). |
| Deleting a framebuffer object | Nothing is submitted (`framebuffer.rs:2321`): a frame is keyed by the target's memory, not by the object. |
| Destroying a context | `eglDestroyContext` releases it first when it is current (`egl.rs:2046-2048`), and the release flushes and finishes (`egl.rs:2081-2084`). `destroy_with` flushes only when the context holds a pending clear (`context.rs:2345-2349`): it relies on "a context that is not current has no open frame". |
| Destroying a surface | The same release when it is current (`egl.rs:1700-1702`), then `attachment_gone` and the free (`:1709`, `:1712`). |
| A context of another share group | It cannot name the texture: its marks are another row of `TARGET_USE`. It shares the back end, so its draws end the open frame by the target change, its swap and its glFlush submit it, and the kick numbers are one sequence. Storage shared through an EGLImage is marked `external` and always waits (`texture.rs:1030`). |

## 3. What an open frame holds that the other context can change

- **Buffers and textures by address.** A draw's vertex streams, index list
  and texture descriptors name GPU addresses of the GL core's storage. What
  keeps that storage alive and unchanged is the kick stamp on the object:
  `last_use` of a buffer or texture, set by `restamp_draw`
  (`draw.rs:793-802`). A write to a buffer a pending kick reads moves the
  buffer to other pages (`detach_from_pending_kick`,
  `src/gl/buffer.rs:172-175`; glBufferData `:442`; a write map `:1188`).
  A write to a texture a pending kick samples waits (`texture.rs:1029-1031`).
  The stamp is one number, the newest reader: with ordered kicks, "the
  newest reader is done" means every reader is done.
- **Pending frees.** A free goes to the OSAL's list with a fence number and
  is released when that kick has completed (`z_gpu_free`,
  `src/osal/zephyr.c:417-449`). The number is the kick being recorded while
  a frame is open, else the last one submitted
  (`pvr_backend_free_fence`, `pvr/backend.rs:12627-12636`). So a shader, a
  texture or a buffer deleted by any context stays mapped until the open
  frame's kick is done.
- **Uniforms.** The PowerVR copies each draw's uniform arrays into the
  frame's GENERAL arena when the draw is recorded (`pvr/backend.rs:10867`,
  `:11519`; `uniforms_host_only`, `:12811`). A later glUniform of any
  context does not reach a recorded draw.
- **Client arrays and staged indices.** Copied into the frame's arena the
  same way; the GL core's staging block is reused only because of that copy
  (`staging_reserve`, `draw.rs:1265-1275`).
- **Programs.** The draw names the shader's USC address. glDeleteProgram
  frees the memory through the same deferred free.
- **Depth/stencil buffers.** The frame holds two slots of `ds`.
  `ds_make_room` never gives up a slot the open frame uses (`open(i)`,
  `pvr/backend.rs:6758-6766`).
- **Resource limits.** The frame's own: 1024 draws
  (`MAX_DRAWS_PER_FRAME`, `:405`), the arenas (768 KiB PDS, 1024 KiB
  GENERAL, `:345-346`), 64 KiB of VDM stream (`:401`), 64 depth-bias and
  256 scissor entries (`:927`, `:931`). When one is full the frame is split
  (`frame_has_room`, `:9809-9814`). The parameter buffer is not held: the
  geometry phase runs when the kick is submitted, a kick being one geometry
  and one fragment job (`driver/src/pvr_render.h:189-190`). Shared between
  frames: the frame sets, the 32 depth/stencil slots, the 4 sample stores
  (`MS_STORES`, `:6556`), the 8 query result areas (`VIS_SLOTS`, `:913`),
  and the render pool the deferred frees return to.

Today the second context cannot hurt any of this, because its first draw,
its swap or the switch itself submits the frame, and from then on the stamps
are exact. With a frame left open, each bullet is a rule the design must
state (section 4, "What the parked frame needs").

## 4. The design

### What Mesa does

- A context switch flushes. `_mesa_make_current`
  (`src/mesa/main/context.c:1451`) calls `st_glFlush` on the context it
  leaves when its release behaviour is the default
  `GL_CONTEXT_RELEASE_BEHAVIOR_FLUSH` (`:1474-1481`, default at `:550`).
  Only a context created with `EGL_CONTEXT_RELEASE_BEHAVIOR_NONE_KHR` skips
  it (`src/mesa/state_tracker/st_manager.c:1059`). The flush submits, it
  does not wait.
- That flush is every batch of the context. V3D: `v3d_pipe_flush` calls
  `v3d_flush`, which submits every job of the context's table
  (`src/gallium/drivers/v3d/v3d_context.c:45-51`, `:56`). Panfrost:
  `panfrost_flush` calls `panfrost_flush_all_batches`
  (`src/gallium/drivers/panfrost/pan_context.c:94-103`,
  `pan_job.c:755`).
- Batches are per context and per framebuffer. V3D keeps `jobs` and
  `write_jobs` in the context (`v3d_context.h:584`, `:592`) and finds a
  job by its surfaces (`v3d_get_job`, `v3d_job.c:324-340`). Panfrost keeps
  32 batch slots and a `writers` table in the context
  (`pan_context.h:140`, `:147`).
- A dependency inside one context is found per resource. V3D:
  `v3d_predraw_check_stage_inputs` calls `v3d_flush_jobs_writing_resource`
  for each sampled texture (`v3dx_draw.c:135-152`), and
  `v3d_flush_jobs_reading_resource` (`v3d_job.c:248`) submits the readers
  before a write. Panfrost: `panfrost_batch_update_access` submits the
  other batch that writes a resource this batch reads
  (`pan_job.c:244-265`).
- A dependency across contexts is not handled. V3D's and Panfrost's tables
  are the drawing context's own, so a draw of context B cannot see a job of
  context A. Freedreno keeps its batch cache in the screen
  (`freedreno_screen.h:144`) and does see the other context's batch, and
  skips it on purpose (`fd_batch_resource_read_slowpath`,
  `freedreno_batch.c:578-594`; the write side at `:548`).

So Mesa's tile drivers get correct sharing from the flush at the switch,
which is the cost this note is about, and an application can turn that
flush off only for a context it promises to flush itself. This design
cannot copy either half: the flush is the cost, and without it Mesa has no
cross-context rule to copy. What it takes from Mesa is the per-resource
check ("submit the batch that writes what I read, and the batches that read
what I write"), applied across contexts, which is possible here because all
contexts record into one back-end state.

### Three designs

**A. An open frame per context.** The back end would keep a frame for each
GL context. Against it: the back end has no notion of a context (section 1),
and a frame's identity is its target. Two contexts of a group that draw
into the same texture would then have two frames for one target, whose
order nothing defines. A context that draws its page and then its own
window still pays the target change. It costs a frame set per context.

**B. An open frame per render target**, as Mesa's batch per framebuffer.
This is the general form: any number of targets stay open, inside one
context too. Against it as a first step: it reorders draws inside one
context, so every dependency of section 2 must be exact for every
application at once, single-context ones included; and each open frame
holds a frame set (about 1.8 MiB) out of four.

**C. Defer only the flush of eglMakeCurrent**, with a dependency check at
the next draw. No memory. But it does not give one kick for the case: the
second context's first draw into the window is a draw into another target,
and `frame_ends_here` submits the page (`pvr/backend.rs:8700-8704`); if it
draws nothing, its `eglSwapBuffers` submits it (`egl.rs:2435`). C helps
only while the second context draws nothing at all. It is the whole answer
for the GC7000, whose stream does not end at a target change.

**Chosen: B, limited to two frames and to the switch.** The back end keeps
the frame being recorded and at most one frame set aside, the parked frame.
Only `eglMakeCurrent` parks, and only a frame whose colour target is a
texture. Reasons:

- It gives one kick a page frame for the case: the page is parked at each
  switch and resumed when its context draws into it again.
- An application with one context sees no change at all: nothing parks
  without a switch, so its kicks are the ones it has today.
- The memory is bounded by one frame set, taken from the four that exist.
- It is B's machinery (a frame struct, a key, the dependency rules) with
  the smallest trigger, so widening it later to more targets is a change of
  the trigger and the slot count, not of the design.

### The rule

At `eglMakeCurrent` from context A to another context (`egl.rs:2114-2128`),
after A's pending clear has been emitted:

- If the open frame's colour target 0 is the storage of a texture of A's
  share group, the texture is not `external`, and the back end can park
  (below): the frame is parked. Nothing is submitted.
- Otherwise `backend::flush()`, as today. A window or pbuffer frame, a
  frame into a renderbuffer, and a release to no context (`egl.rs:2081-2084`,
  flush and finish) are unchanged.

The parked frame is resumed when a draw arrives whose target matches it
(every row of `frame_ends_here`) and no other frame is being recorded; it
becomes the frame being recorded again, with its set, its cursors and its
depth/stencil.

The parked frame is submitted, before the thing that needs it, when:

1. A draw of another frame samples a texture whose `TARGET_USE` names it,
   as colour or as depth.
2. A draw of another frame starts to render into a texture that the parked
   frame renders into or reads (same colour texture with another
   depth/stencil, a texture it sampled).
3. The CPU reads or writes something it wrote or reads: every site of
   section 2 that calls `backend::flush()`, `finish()` or `wait_kick` with
   a number that names it. These sites need no change, because
   `backend::flush()` keeps meaning "submit everything" (the parked frame
   first, then the one being recorded) and `wait_kick` of a parked frame's
   number submits it.
4. glFlush, glFinish, eglWaitGL, a sync creation, a query result, in any
   context. This is the careful choice for the first version; whether
   glFlush of the other context may leave the page parked is decided after
   the board run, with the application's trace.
5. Its storage or its depth/stencil object is released
   (`texture_released`, `attachment_gone`), a context or a surface is
   destroyed, the display terminates, the back end shuts down.
6. A limit: the slot is taken (a second texture frame at a switch is
   flushed as today, the first stays parked), a draw needs the
   depth/stencil slot or the frame set it holds, an allocation fails or a
   free is refused while it holds frees back, or it was parked more times
   than its number list holds.

`eglSwapBuffers` submits the frame being recorded only. It must not submit
the parked page, or the page is cut at every window frame.

A frame is never parked when it counts a query (`vis_frame != 0`), is a
mipmap level's frame, renders at 4x, when fewer than three frame sets are
configured (`pvr_backend_set_frame_arenas`, `pvr/backend.rs:12648`), or
under `PVR_BACKEND_OPT_ONE_IN_FLIGHT`. It is flushed as today.

### Where it lives

(As built, section 6: the frame is a saved copy, the hooks are seven, and
the switch is a run-time option, not a cargo feature.)

- `src/pvr/backend.rs`: the open frame's fields become one struct
  (`Frame`), and `Backend` holds two: the one recorded and `parked`.
  Parking and resuming swap them. The parked frame keeps its frame set; the
  rotation at `frame_begin_with` (`:7397`) steps over that set. The kick's
  `ctx` is taken when the frame begins, not at the flush.
- The GL core reaches the back end through three new hooks
  (`src/gl/hooks.rs`, beside `samples_rendered_depth`): park the open
  frame, submit the frame being recorded only, and "does this kick number
  name the parked frame". They are hooks and not entries of
  `YakoglBackend`, so no table literal in `tests/` changes. A back end
  without them answers "cannot park", and the switch flushes as today.
- `TARGET_USE` stays as it is, per share group. No per-context frame state
  is added to the GL core.

### What the parked frame needs

(As built, section 6: the back end keeps its own numbers, and holds the
frees itself; the OSAL is not changed.)

**Its own kick number.** Today a frame's number is `last_fence + 1`, and it
is right because nothing is submitted while the frame is open. A parked
frame breaks that: the window frame submitted next takes that number, and
every stamp made for the page (its `TARGET_USE`, the `last_use` of what it
read, the frees tagged for it) would name the window's kick and look
complete when that kick is done. The rule:

- When a frame is parked, the number it was recorded under is taken out of
  the sequence: no kick is ever submitted with it. The frame keeps a short
  list of such numbers, one per time it was parked.
- `kick_pending` of a listed number is true while the frame is open, and
  after its submit it is "the frame's own kick is pending". `wait_kick` of
  a listed number submits the frame and waits for it.
- Whether the driver's kick counter can skip a number, or the back end must
  keep its own numbers and a small table to fences, is read in
  `driver/src/pvr_render.c` in step 2. Either way the GL core sees one
  ordered sequence with holes.

**Stamps that are not overwritten.** A stamp is one number. If the window
frame samples an atlas the parked page also sampled, `restamp_draw` would
replace the page's number by the window's, and a write after the window's
kick would change texels the page has not read yet. The rule: a stamp that
names the parked frame is kept when a draw of another frame restamps the
object. When the parked frame is submitted while another frame is being
recorded, its numbers stand for that other frame's kick, the newest then
known, so the kept stamp still covers both readers.

**Frees held back.** `pvr_backend_free_fence` answers the parked frame's
number while one is parked, and the OSAL releases a free by asking
`pvr_backend_kick_pending` of its tag instead of comparing with the
completed fence (`zephyr.c:433-437`, `drain_pending_frees`, `:328`). A delete by the second
context then waits for the page, as it waits for the open frame today.

**Its depth/stencil slots.** `ds_make_room` treats the parked frame's slots
as it treats the open frame's (`pvr/backend.rs:6758`); with no slot free
the parked frame is submitted and the draw tries again.

**No reader that does not look.** Row 1 of the table in section 2 is the
case that is silent today: a plain sampled colour texture depends on its
render only through the target change. With a parked frame the sampling
draw must look: at the place the bind takes `target_kick`
(`draw.rs:5569`), a number that names the parked frame submits it first.
The same check at `stamp_target_use` (`framebuffer.rs:238`) gives rule 2.

### Cost in memory

None new in the first version. The parked frame holds one of the four frame
sets, 768 KiB of PDS and 1024 KiB of GENERAL arena plus the 64 KiB stream
and the small tables (`pvr/backend.rs:340-346`, `:401`); while it is parked
three sets rotate, so one kick fewer is recorded ahead of the GPU. The
second `Frame` in `Backend` is a few KiB of static data. If the board run
shows waits at the frame-set rotation (`OSAL_WAIT_SITE_FRAME_SET`, `:7398`)
a fifth set is about 1.8 MiB of the render pool; that is a decision for
the measurement, not part of this design.

### What stays as today

- Every frame into a window, a pbuffer or a renderbuffer.
- Every application with one context.
- The release to no context, which flushes and finishes.
- V3D, Mali and the GC7000, until their own steps. On the GC7000 design C
  is enough. V3D 4.2 and Mali have two sets or slots and V3D 7.1 one, so
  parking there needs one more first.
- `TARGET_USE`, the settle paths, the swap's wait.

## 5. Risks, tests, steps

Each test is a file under `tests/`, with the real GL core, the real EGL and
the PowerVR back end over the host OSAL. Each declares
`//! gate: test host-test,gpu-powervr,shaderc-online` in its header, which
gives the row `test host-test,gpu-powervr,shaderc-online (tests/<name>.rs)`.
None pins a count of checks. All use two contexts of one share group, A
drawing a page into a texture through a framebuffer object and B drawing
the window, unless said.

| Risk | Test | What it proves |
| --- | --- | --- |
| The design does not give one kick | `egl_open_frame_one_kick.rs` | A draws half the page, B draws and swaps a window frame that does not sample it, A draws the rest, B samples it and swaps. The page is one kick holding every page draw and no load quad; the first window kick is submitted before it, the second after. With the hooks absent the same calls give today's kicks. |
| The second context samples a page that is still open | `egl_open_frame_sample.rs` | B samples the page texture mid-frame: the parked frame is submitted before B's kick, colour and depth texture both; the rest of the page is a second kick that loads the first. |
| A render into something the page read, or into the page's texture with another depth | `egl_open_frame_write.rs` | The parked frame is submitted before the other frame's first draw. |
| Delete while open | `egl_open_frame_delete.rs` | B deletes the page texture, a buffer, a texture and a program the page's draws use: no storage is released before the page's kick has completed (the OSAL's free events), and the page's kick is submitted before its target's storage goes. |
| A write to shared data under an open frame | `egl_open_frame_stamps.rs` | B writes a buffer and a texture that both the page and the window used, after the window's kick completed: the buffer moves to other pages, the texture write submits and waits for the page. One case per stamp kind of `restamp_draw`. |
| A fence or a wait that misses the page | `egl_open_frame_fence.rs` | A sync created by A after its draws covers the page; a sync created by B while the page is parked is signalled only after the page's kick; `eglSwapBuffers` of B neither submits nor waits for the page; the swap's wait for the window's previous frame still waits for that frame. |
| Read back of stale pixels | `egl_open_frame_readback.rs` | glReadPixels, glCopyTexSubImage2D, glBlitFramebuffer, glGenerateMipmap and glTexSubImage2D of the page texture from B: the page's kick is submitted and, where the CPU reads, completed first. |
| A frame left behind | `egl_open_frame_destroy.rs` | eglDestroyContext of A while its page is parked, eglDestroySurface, a release to no context, eglTerminate: the page is submitted before any memory goes and no frame is open afterwards. |
| A limit met while parked | `egl_open_frame_limits.rs` | Two frame sets configured: nothing parks. Every depth/stencil slot in use, the arena full after a resume, more parks than the number list holds, a second texture frame at a switch: each ends as section 4 says, and no draw is lost. |
| Another share group | a case in `egl_open_frame_one_kick.rs` | B in a group of its own: the page stays parked across B's frames, and B's deletes wait for it. |
| Other back ends change | the existing EGL tests of `src/gl/egl.rs` over the fake table | The table has no hooks: the switch flushes as today. |

The kick-number rule is also a risk for the board: a number that is never
submitted must not confuse the HWPerf drain or the frame-set waits. That is
for the board session of step 5, not a host test.

Steps, one pull request each, PowerVR first:

1. `Frame`: the open frame's fields of `Backend` move into one struct. No
   behaviour changes; the existing PowerVR tests are the proof.
2. Kick numbers: the list of numbers taken out of the sequence, in
   `kick_pending`, `wait_kick` and `free_fence`, and the OSAL's release
   asking the back end. Nothing parks yet; a test knob drives it.
3. The back end parks, resumes and submits by the rules of section 4
   (frame-set rotation, depth/stencil slots, `texture_released`,
   `attachment_gone`, shutdown), driven from back-end tests through a test
   knob. No GL core caller yet.
4. The GL core: the hooks, `eglMakeCurrent`, the stamp rule in
   `restamp_draw`, the two checks, the swap's own submit, the destroy
   paths, and the tests above. Behind a cargo feature that is off.
5. A board session on the AM62P with the application's sequence: the
   kicks a page frame and the TA and 3D time, as a slice under
   `tools/cts/log/`. Then the feature becomes the default.
6. The GC7000: design C, its own pull request and tests.
7. V3D and Mali: issues of their own, each with the set or slot it needs.

## 6. As built (PowerVR, 2026-12-26)

Steps 1 to 4 of section 5 are one change. The switch is
`egl_set_open_frame_parks(1)` (`src/gl/egl.rs`), off by default: with it off
no frame parks, no free is held, and every kick is the kick of before. The
other back ends answer `OpenFrameHooks::NONE` (`src/gl/hooks.rs`) and are
not changed. Nothing ran on hardware.

### Where the build differs from sections 4 and 5

- **A run-time switch, not a cargo feature.** Section 5, step 4 said "behind
  a cargo feature that is off". The switch follows
  `gl_set_reattach_same_keeps`: one binary takes both paths, so one test
  compares them, and the board session of step 5 turns it on from the
  application's image without a second build. It becomes the default by
  changing one initial value.
- **`Frame` is a saved copy.** The frame's fields stay where they are in
  `Backend`. `Frame` (`src/pvr/backend.rs`) holds a copy of them,
  `frame_save` and `frame_load` move a frame out and in, and `Backend` has
  the one frame being recorded and `parked`. Moving every field into a
  struct would have touched each of the back end's functions for no change
  of behaviour. A field added to the frame later has to be added to `Frame`
  too; `frame_save` names every field, so the struct does not compile
  without it. The per-frame caches of uploaded programs are not kept: a
  frame loaded again starts them empty.
- **The back end keeps its own kick numbers.** The driver's fence is its
  kick sequence, which is also the value the firmware's completion
  timeline counts in (`driver/rust/src/gpu/pvr/render.rs`, `seq`; the
  question section 4 left for step 2), so no number is skipped there. A
  kick number is now its fence plus `id_base`,
  plus one for each number taken out at or below it (`Backend::holes`,
  `id_of_fence`, `fence_of_id`). With no frame ever parked a number is its
  fence, as before. A frame carries the numbers it was recorded under
  before its present one (`frame_ids`); at its submit they go to its frame
  set (`FrameSet::ids`), and each is pending until that kick has completed.
- **A parked frame submitted around the frame being recorded** takes that
  frame's number. That number, and the parked frame's own, become earlier
  numbers of the frame being recorded (`flush_parked`). This is the rule of
  "Stamps that are not overwritten", and it also covers the stamps the
  frame being recorded made for itself, which section 4 did not say.
- **Frees are held in the back end, not asked by the OSAL.** The OSAL tags
  a free with a fence, and no fence is known for a parked frame. Instead of
  teaching every OSAL to ask, the wrappers `osal::gpu_free` and
  `osal::gpu_alloc` (`src/core/osal/mod.rs`) take two hooks the PowerVR
  sets while the switch is on. A free made while a frame is open or parked
  waits in the back end (`HELD`, 256 blocks) and reaches the OSAL when
  every frame open at the time has been submitted, tagged as before. When
  the list is full, or the OSAL refuses an allocation, the parked frame is
  submitted, the frame being recorded is pinned as the next kick (it cannot
  park any more), the frees go, and the allocation is tried once more. The
  back end's own frees and allocations do not pass the hooks: such a free
  joins the same list (`held_free`), where the last 32 places are kept for
  them, since the back end cannot submit a frame from inside itself. A held
  free never goes to the OSAL early. If the list is full all the same, the
  block is kept and never freed (one log line): losing a block is the
  lesser harm, the choice `pvr_backend_shutdown` makes too. A parked frame
  whose submit fails is dropped whole (one descriptor, nothing reached the
  GPU), so nothing reads the held blocks for it and they go as above;
  while a frame is still parked they never go.
  `src/osal/zephyr.c` is not changed.
- **Seven hooks, in one struct** (`OpenFrameHooks`): the switch, the open
  frame's colour address, park, submit the frame being recorded only, "does
  this number name the parked frame", submit the parked frame, and the last
  kick submitted (for the swap, below). They reach a submit through the
  installed table's `flush`, never by name: the hooks are in every link, a
  host test on a mock table included, which has no command generators.
- **`finish` does not submit the parked frame; `flush` does.** A swap of a
  window drawn in place finishes, and must not cut the page. Every place
  that finishes for a dependent flushes or waits by number first; the one
  place that did not (a native cube or array copy of a rendered texture)
  is behind rule 1's check.
- **The swap reads the last kick submitted**, not `kick_id() - 1`: with a
  frame parked, `kick_id()` is past the number taken out for it, and a
  window frame that drew nothing would no longer look idle.
- **`PvrRenderKick::ctx`** is the context the frame began in.
- **The next frame set** is the one that was the set being recorded
  longest ago (`Backend::next_set`), never the parked frame's, and no
  longer `cur + 1`. A kick is submitted from the set being recorded, so
  that is the set whose kick is the oldest, or one with no kick yet, and
  the wait at `frame_begin_with` is for the oldest kick. The rotation is
  right only while every frame is submitted from the set it began in, in
  order. A page taken up again is submitted after the window frame
  recorded meanwhile, from an older set; the rotation then gave the page's
  next frame the window kick's set, the kick posted just before the
  page's, and waited for it while older sets were free (found on the
  AM62P, issue #31691). With no frame ever set aside a set is taken only
  when a frame begins, so the order is the rotation of before, exactly:
  this is not keyed on the switch. With four sets a page frame keeps clear
  of the two kicks posted last and so does the window frame; with three,
  two sets rotate beside the parked page's and the window frame keeps
  clear of the last kick only.

### Why the open frame is within EGL 1.5 3.7.3

EGL 1.5 3.7.3 says of `eglMakeCurrent`: "If the calling thread already has
a current context of the same client API type as ctx, then that context is
flushed and marked as no longer current." A flush is defined by OpenGL ES
3.0.6 5.1: glFlush "indicates that all commands that have previously been
sent to the GL must complete in finite time." It promises completion, not a
submit at that moment, and no query reports a submit.

What a program can see of a frame that renders into a texture is: the
texels (a read, a copy, a draw that samples them, a write that must land
after them), a sync object or a query result, another user of the storage
(an EGLImage), and the end of the objects. Each of these submits the parked
frame first (the rules of section 4 and the cases below), and a wait among
them waits for its kick. So every run gives what a submit at the switch
would have given, at another time. A frame into a window, a pbuffer or a
renderbuffer is never parked: a window is seen by the display.

What is not kept is the letter for a frame nobody ever depends on: it
completes at the next glFlush, glFinish, sync, release or eglTerminate of
any context, not by itself. Nothing can see that. It is the reason the
switch is the application's to turn on until the board run, as
`EGL_CONTEXT_RELEASE_BEHAVIOR_NONE_KHR` is in Mesa.

### Cases the study left open, as decided

Each has a test (below).

- **glFlush, glFinish, eglWaitGL, a sync, a query result of any context**
  submit the parked frame (rule 4, the careful choice). Whether glFlush of
  the other context may leave it is still for the board run.
- **`eglMakeCurrent` to the same context on another surface** does not
  park (the rule says "to another context") and submits the frame being
  recorded only. So does a switch whose own frame cannot be parked while
  another context's frame is parked: that frame stays.
- **A draw of another context into the parked frame's own target** (a
  framebuffer object of its own with the same attachments) joins the
  parked frame. A frame is its target, not its context (section 1), and GL
  orders the draws of one thread whatever the context.
- **A draw into the parked frame's colour or depth/stencil that is not its
  target** (the same texture with another depth) submits it first. The
  back end sees this by address (`FrameKey::shares_target`).
- **An EGLImage made from a GL texture or renderbuffer** submits the parked
  frame (EGL 1.5 3.9: the image's siblings share the storage, and a sibling
  is another texture name, which rule 1 does not follow). The storage is
  `external` from then on and a frame into it is not parked again.
- **Deleting the context that parked the frame** submits it even when its
  share group lives on (EGL 1.5 3.7.3 flushed it when it was released;
  nothing of that context is left pending past its end).
  eglDestroySurface submits it too.
- **glGenerateMipmap** of any texture submits the parked frame: the levels
  are drawn by the back end, outside rule 1's check.
- **A frame parked four times** is submitted at the next switch
  (`PARK_IDS`); it can park again as a new frame.

### Not built, or not tested on the host

- No pixels: the host has no PowerVR rasteriser. "The same texels" is
  shown as the same kick: target, background, load and store state, and
  the same draws in the same order
  (`the_one_kick_is_the_kick_of_the_same_draws_without_a_switch`).
- Every depth/stencil slot in use: the code submits the parked frame and
  tries again (`draw_one`), but a slot that holds contents GL keeps still
  cannot go, so the draw is refused as before. No test.
- The arena full after a frame is taken up again: the split is the one of
  every frame (`frame_has_room`). No test of its own.
- The HWPerf drain and the frame-set waits with numbers that skip: the
  board (section 5).

### Tests

`tests/egl_open_frame_*.rs` over `tests/common/pvr_egl_rig.rs` (the real
EGL, GL core and PowerVR back end; a host OSAL that records kicks, waits
and frees), each `//! gate: test host-test,gpu-powervr,shaderc-online`:
`one_kick`, `sample`, `write`, `delete`, `stamps`, `fence`, `readback`,
`destroy`, `limits`, as the table of section 5, and `sets` (the next
frame set, above). The back end's half
(numbers, park, take up again, submit around a recorded frame) is in
`src/pvr/backend_tests.rs`.

The header's row also puts each file into the suite's other sets with
these features (`report-es2`, `precompiled-shaders`), so the rig's shaders
are GLSL ES 1.00 and the one case that needs OpenGL ES 3.0
(glBlitFramebuffer) is left out of a `report-es2` build.

### The board session (step 5)

On the AM62P, with the application's page: call
`egl_set_open_frame_parks(1)` once after `eglInitialize`, and record with
it off and on in one session:

- kicks a page frame, page TA and 3D time (HWPerf), against the
  figures of issue #31691 ("The cost");
- `pvr_backend_parked_counters`: parks, frames taken up again, frames
  submitted for a dependent. A submit count near the park count means
  something in the application's frame depends on the page early (a glFlush
  of the window's context, a sync, a free that fills the list), and names
  what to look at next;
- that the HWPerf drain attributes the page's kick to the page's context,
  and that no wait times out (`pvr_backend_wait_timeouts`) with kick
  numbers that skip;
- waits at the frame-set rotation with three sets in rotation
  (`OSAL_WAIT_SITE_FRAME_SET`);
- the picture: the page and the window as with the switch off.
