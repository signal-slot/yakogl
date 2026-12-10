<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# PowerVR: separate depth and stencil attachments in ES 3.0 (NS-DEPTH-STENCIL)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `93bca01`, `5ba5cc97`, `0b17df0d`, `a60104c2`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Separate depth and stencil attachments in ES 3.0 (NS-DEPTH-STENCIL): the 12
AM62P NotSupported cases are allowed by the specification; what supporting
`GL_EXT_separate_depth_stencil` would take.

Status: decision, host-read only. Written 2026-11-28 for plan #400 from the
tree at `7183f671`. Nothing was built, run or measured for this note; the
board results it cites are the ones already recorded in the code comments
it quotes. Marks: **read** (in a file of this tree or of the pinned dEQP),
**recalled** (not in the tree, from memory of a Khronos text),
**predicted** (not run).

**Answer.** The 12 cases are legitimately NotSupported: ES 3.0 does not
merely allow `GL_FRAMEBUFFER_UNSUPPORTED` for a depth and a stencil
attachment that are two images, it names that status for it, and dEQP skips
the cases on the missing extension string before it touches the GL. The
cause is **known**, not a defect, and needs no PowerVR change for stage 4.
The hardware is not the obstacle: the ISP takes the stencil from a base of
its own, and the PowerVR back end already draws that way in the ES 2.0
build, measured on the AM62P. Running the 12 cases is an optional extension
(`GL_EXT_separate_depth_stencil`) that needs one GL-core change and one
PowerVR change (section 4); 9 of the 12 need the PowerVR one.

## 1. The 12 cases

`7183f671:docs/es3/am62p-gles3-notpass.tsv`, lines 225-236 (rows
11-21, build `b25997e4`, run 2026-11-27), all with the message
`Separate depth and stencil buffers not supported`:

| depth format | cases (`dEQP-GLES3.functional.fbo.blit.depth_stencil.` + ) |
|---|---|
| `DEPTH_COMPONENT16` | `depth_component16_stencil_index8_{basic,depth_only,scale,stencil_only}` |
| `DEPTH_COMPONENT24` | `depth_component24_stencil_index8_{basic,depth_only,scale,stencil_only}` |
| `DEPTH_COMPONENT32F` | `depth_component32f_stencil_index8_{basic,depth_only,scale,stencil_only}` |

`tools/cts/gles3-mustpass.txt` has 28 `fbo.blit.depth_stencil` cases; the
other 16 (one image on the points) are not in the not-pass list. The same
12 are NotSupported on the Pi 4 (`docs/notes/v3d-fbo-blit.md` 3.5, group
G7): the answer comes from the GL core, not from a back end.

## 2. Question 1: does ES 3.0 allow the refusal?

Yes, and it is the status the specification names.

**The specification.** OpenGL ES 3.0.6, section 4.4.4.2 "Whole Framebuffer
Completeness", lists the conditions of a complete framebuffer, each with
the status that reports its failure. Two of them (**recalled**; the first
is also quoted word for word in dEQP, below):

> Depth and stencil attachments, if present, are the same image.
> { FRAMEBUFFER_UNSUPPORTED }

> The combination of internal formats of the attached images does not
> violate an implementation-dependent set of restrictions.
> { FRAMEBUFFER_UNSUPPORTED }

ES 2.0 has no same-image condition (its 4.4.5 has only the
implementation-dependent one), which is why the ES 2.0 build reports such a
framebuffer complete. `GL_EXT_separate_depth_stencil` is the extension that
removes the first condition for ES 3.x (**recalled**: the registry text is
not in the tree; what dEQP does with the name is **read**, below).

**The GL core** follows the text (`src/gl/framebuffer.rs:969-981`,
`check_status`, **read**):

```rust
/* ES 3.0 4.4.4.2: "the depth and stencil attachments, if present, are
 * the same image" (GL_EXT_separate_depth_stencil, which would lift it,
 * is not claimed), else GL_FRAMEBUFFER_UNSUPPORTED, whatever colour
 * attachments there are (dEQP attachment_combinations). ES 2.0 allows
 * separate images. */
if !crate::REPORT_ES2
    && fb.depth.type_ != GL_NONE
    && fb.stencil.type_ != GL_NONE
    && (fb.depth.type_, fb.depth.name, fb.depth.level, fb.depth.layer)
        != (fb.stencil.type_, fb.stencil.name, fb.stencil.level, fb.stencil.layer)
{
    return GL_FRAMEBUFFER_UNSUPPORTED;
}
```

The extension string list (`src/gl/state.rs`) does not name
`GL_EXT_separate_depth_stencil`; the only other mention in `src/` is the
constant `src/core/gl_consts.rs:1493`.

**dEQP** (VK-GL-CTS at `93bca01`, the commit `tools/cts/deps.toml` pins;
the files were read from that commit, **read**):

- `modules/gles3/functional/es3fFramebufferBlitTests.cpp:498-507`, the
  12 cases' own pre-check. They never reach `glCheckFramebufferStatus`:

  ```cpp
  void preCheck(void)
  {
      if (m_depthFormat != GL_NONE)
          checkFormatSupport(m_depthFormat);
      if (m_stencilFormat != GL_NONE)
          checkFormatSupport(m_stencilFormat);
      if (!m_context.getContextInfo().isExtensionSupported("GL_EXT_separate_depth_stencil") &&
          m_depthFormat != GL_NONE && m_stencilFormat != GL_NONE)
          throw tcu::NotSupportedError("Separate depth and stencil buffers not supported");
  }
  ```

  The group is built at `:1085-1146`: every depth format crossed with
  `STENCIL_INDEX8`, a packed depth format never paired with a separate
  stencil ("Do not try separate stencil along with a combined
  depth/stencil", `:1111`). That gives exactly the 3 x 4 names of section 1.
- `modules/gles3/functional/es3fFboTestCase.cpp:94-103`: a framebuffer that
  answers `GL_FRAMEBUFFER_UNSUPPORTED` inside any `FboTestCase` ends the
  case as `QP_TEST_RESULT_NOT_SUPPORTED`, not as a failure.
- `modules/gles3/functional/es3fFboCompletenessTests.cpp:220-225`: the
  completeness checker expects the refusal when the extension is absent,
  quoting the specification:

  ```cpp
  // "Depth and stencil attachments, if present, are the same image."
  if (!m_ctxInfo->isExtensionSupported("GL_EXT_separate_depth_stencil"))
      addFBOStatus(GL_FRAMEBUFFER_UNSUPPORTED, "Depth and stencil attachments are not the same image");
  ```

So without the extension string the refusal is what dEQP's
`fbo.completeness` cases ask for, and answering complete without naming the
extension would turn those into failures. The two answers move together:
the string and the status.

## 3. Question 2: can the ISP use a depth and a stencil buffer from different allocations?

Yes. It is in the register set, the back end does it, and it has run on the
board.

**The registers** (`third_party/mesa-26.2.1/src/imagination/csbgen/rogue/cr.xml`,
**read**):

- `ISP_ZLOAD_BASE` (`:572-574`) holds one address; `ISP_STENCIL_LOAD_BASE`
  (`:576-579`) holds another address and a bit 0 `enable`.
- `ISP_ZLSCTL` (`:549-570`) has load and store enables for each half
  (`zloaden`/`sloaden`, `zstoreen`/`sstoreen`) and a stencil extent of its
  own (`zlsextent_x_s`, `zlsextent_y_s`, `stencil_extent_enable`).
- `ZLS_FORMAT_TYPE` (`:145-154`) marks `F32Z` and `16BITINT` "Separate
  depth and stencil" and `24BITINT` and `F64Z` "Packed depth and stencil".

**The back end** (`src/pvr/backend.rs`, **read**):

- `DsKey` (`:1614-1630`) has three kinds: `DS_PACKED` (one D24S8 per
  `GlesDraw::ds_id`), `DS_DEPTH` (a depth object's own D24S8) and
  `DS_STENCIL` ("a stencil object's separate buffer (`stencil_id`), read
  through CR_ISP_STENCIL_LOAD_BASE's enable").
- `zs_keys` (`:2401-2418`) chooses them: an FBO whose depth and stencil are
  two objects gets a `DS_DEPTH` and a `DS_STENCIL` buffer; one object on
  both points, a window or a stencil-only FBO keeps the packed buffer.
- `split_zs_on` (`:2222-2234`) is always true outside a `test-knobs` build.
- The kick words (`:10911-10926`): `isp_zload_store_base` is the depth
  buffer's address; `isp_stencil_load_store_base` is the stencil buffer's
  address with `enable` set when the frame has one (`frame_s`,
  `:2011-2016`), else the depth buffer's address with `enable` clear
  (packed).
- The comment at `:2175-2199` records the board result: "on, measured on
  the AM62P: dEQP fbo 646/0 apart against 632/14 packed, and gl_test 123
  zsapart passing, both at 5ba5cc97 and again on the identity-keyed build
  at 0b17df0d". Those are dEQP-GLES2 results (`report-es2`), where the GL
  core reports the framebuffer complete.
- The host test `split_depth_and_stencil_share_the_depth_between_fbos`
  (`src/pvr/backend_tests.rs:2208-2265`) pins the words: one depth base for
  two FBOs, a stencil base each, bit 0 set, different from the depth base.

**Partial render** (`docs/notes/pvr-pr-zs.md`, "The decision"): the 3D_PR
command keeps the normal `ZLOAD_BASE` / `STENCIL_LOAD_BASE`, and
`src/pvr/pr_zs.rs` carries `stencil_load_base` unchanged into it. A frame
with a separate stencil buffer therefore stores to and reloads from the
same two buffers across a partial render; no word is added for the split.

**`docs/notes/pvr-frameset-depth.md`** is not about depth buffers: its
"depth" is the number of frame sets in the queue (4, 6, 8). It has nothing
on depth/stencil allocations and does not bear on this question.

**In an ES 3.0 build the split is never reached.** `check_status` refuses
two images, so `depth_id != stencil_id` with both non-zero does not occur
in a draw, and `zs_keys` only gives `DS_PACKED` or a lone `DS_DEPTH`.

**What is not known.** Two things the code says itself:

1. The layout of the bytes in a separate stencil buffer. `:2190-2194`:
   "Mesa never pairs a depth buffer with a separate stencil ... so the
   stencil buffer is given a whole D24S8 buffer's bytes whatever the ISP
   stores per sample (the ISP's separate-stencil layout is still unread;
   the pictures agree)". Drawing and testing work because the ISP reads
   back what it stored; the CPU has never read it.
2. The format pairing. The back end sets `24BITINT` (cr.xml: "packed") for
   the depth while enabling the separate stencil base. It works on the
   board (the fbo 646/0 above), but it is not a combination Mesa uses, so
   there is no reference for it.

## 4. Question 3: what the change would be

Drawing into separate images is done. What the 12 cases add is the blit:
`BlitDepthStencilCase::render` (`es3fFramebufferBlitTests.cpp:509-`) clears
both FBOs with `glClearBufferfi(GL_DEPTH_STENCIL, ...)`, draws, and calls
`glBlitFramebuffer` with the depth bit, the stencil bit or both. The blit is
a CPU copy in the GL core (`src/gl/blit.rs:39-65`) through the back end's
`depth_resolve`, `stencil_resolve` and `ds_write`.

On the PowerVR today:

- Depth: `pvr_backend_depth_resolve` reads and `pvr_backend_ds_write` writes
  a `DS_DEPTH` buffer as packed D24S8 words; nothing refuses it.
- Stencil: `pvr_backend_stencil_resolve` answers `-ENOTSUP` for a
  `DS_STENCIL` buffer (`:6480-6482`; doc comment `:6439-6447`: "a stencil
  kept apart ... is stored in the ISP's separate-stencil layout, which is
  unread"), and `pvr_backend_ds_write` does the same (`:6566-6568`). The GL
  core then refuses the blit with `GL_INVALID_OPERATION`.

So, **predicted**: with the GL-core gate alone lifted, the three
`*_depth_only` cases would run (the copy is depth only) and the nine
`*_basic`, `*_scale` and `*_stencil_only` cases would turn from
NotSupported into Fail. The order of the work is fixed by that.

**Step 1, PowerVR (`src/pvr/backend.rs`, with a host test; no `src/gl`
change).** Make a separate stencil buffer readable and writable by the CPU:
`pvr_backend_stencil_resolve` and `pvr_backend_ds_write` handle
`DS_STENCIL` instead of answering `-ENOTSUP`, and `ds_seed_staged` seeds one
from a staged plane. It needs the layout first, which is one AM62P session:
draw a known stencil pattern (for example a different value per 8x8 block
at a non-square, non-tile-aligned size) into an FBO with a
`DEPTH_COMPONENT16` and a `STENCIL_INDEX8` renderbuffer, flush, and dump the
`DS_STENCIL` buffer's bytes; read from it the bytes per sample, the row
pitch (ZLS-tile-aligned or not) and whether it is row-linear. The host test
then pins the layout the board showed. The ES 2.0 build can run this
session as it is, because it already reaches the split.

A packed pair buffer in ES 3.0 builds (no split when both points are
renderbuffers) would avoid the unknown layout, but it brings back the
defect the split fixed (two FBOs sharing a depth renderbuffer with a
stencil each get a depth each; the 14 fbo.render failures of `a60104c2`).
Not proposed.

**Step 2, GL core (`src/gl/**`, named here, not designed by this note).**

- `src/gl/framebuffer.rs` `check_status` (`:969-981`): the same-image
  refusal applies only when `GL_EXT_separate_depth_stencil` is not listed.
- `src/gl/state.rs`: the extension string, listed per back end (a new
  back-end constant in `src/core/backend.rs` in the style of
  `DEPTH_ONLY_TARGETS`), so that a back end that has not done its own
  step 1 keeps the refusal. The V3D can already hold the two halves apart
  (`docs/notes/v3d-fbo-blit.md` 3.5).
- The tests that pin the refusal follow the constant:
  `src/gl/framebuffer.rs:5410-5411` and `:8460`, `src/gl/draw.rs:8113-8114`
  and `:8235-8237`, and the back-end tests gated on `report-es2` for this
  reason (`src/v3d/backend_tests.rs:8331`, `:8486`,
  `src/mali/backend_tests.rs:5070`, `src/mali/frame_formats_tests.rs:268`).
- `src/gl/blit.rs` needs no change if step 1 keeps the entries' contract
  (**predicted**).

Claiming the extension moves dEQP's `fbo.completeness` expectations too
(section 2): with the string, separate images must be complete, and a
packed format on one of two separate points may still be refused (the
"potential" statuses at `es3fFboCompletenessTests.cpp:227-237`).

**Value.** 12 NotSupported cases become runnable; no Fail goes away, and
stage 4's goal (0 Fail) does not depend on it. `docs/notes/v3d-fbo-blit.md`
3.5 rates the same work "lowest value of the groups" on the Pi 4.

## 5. The wording that makes the cause 'known'

For `tools/cts/am62p-notpass-causes.py`, cause `NS-DEPTH-STENCIL`:

> allowed by ES 3.0.6 4.4.4.2 (depth and stencil must be one image, else
> FRAMEBUFFER_UNSUPPORTED); dEQP skips on the missing
> GL_EXT_separate_depth_stencil; optional, not a defect

with this note as its document. The rule's present document reference
(`fbo-fix-designs.md 2, 7`) is about the 4x MSAA depth/stencil blits, which
are other cases.
