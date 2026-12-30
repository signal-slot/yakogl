<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# GC7000UL: R8, RG8 and RG16F colour targets keep 0 in the green and blue they lack (design)

Why an R8, RG8 or RG16F texture that the GC7000UL draws into or clears
must keep 0 in the green and blue its format lacks and its store has, how
`src/vivante/narrow_rt.rs` does that,
and what of the family `gc-narrow-target`
(`tools/cts/x2-gles3-families/gc-narrow-target.txt`, issue #24) it does
not explain. Measured on the Armadillo-X2, which stands in for the Verdin
i.MX8MP (same SoC and GPU).

## 1. The cause

The GL core holds an `R8` or `RG8` image (texture or renderbuffer) as
RGBA8888 texels (`es3_formats`, `renderbuffer_surf_format`), and the
GC7000 back end draws it as the RGBA8888 surface (PE A8R8G8B8). The
texture unit samples a texture from that store as A8B8G8R8 with the
format's own swizzle (`texture::descriptor_swizzle`): green and blue read
the bytes as they are. ES 3.0 3.8.13 (table 3.11) reads 0 there, which
holds only while nothing wrote them; an upload writes 0.

Before this change the pixel engine wrote them: a draw's COMPONENTS mask
left only alpha out (`GlesDraw::target_alpha_bits`), and a clear stored
the application's green and blue. A later look-up of the texture showed
them. dEQP-GLES3 `fbo.render.shared_colorbuffer.tex2d_{r8,rg8}*` and
`shared_colorbuffer_clear.tex2d_{r8,rg8}` draw their result by sampling
the texture into the window, so they failed on the X2, while the `rbo_`
variants (read with glReadPixels, which fills the absent channels since
the read-back fix of `tests/es3_narrow_fb_gc.rs`) and
`repeated_clear.sample.tex2d.*` (sampled into another R8 or RG8 target,
then read back) passed.

An `RG16F` texture is the same case in a wider store. The GL core holds it
as the RGBA16F surface (four halves; `RGB16F` and `RGBA16F` are held in it
too), and the texture unit samples the halves as they are, so the blue a
draw or a clear wrote showed in the next look-up. The
`shared_colorbuffer{,_clear}.tex2d_rg16f*` cases failed on the X2 for it,
while the `rbo_rg16f` ones, which nothing samples, and the `RGB16F` ones,
which lack no blue, passed.

The V3D had the same defect (docs/notes/v3d-fbo-render.md, cause F2) and
the GL core fixed it for that build only (`framebuffer::NARROW_COLOR_RT`,
the draw's mask and the clear value). The PowerVR writes 0 and 1 into the
absent lanes with its PBE swizzle.

## 2. What the back end does

Mesa's etnaviv keeps real R8 / G8R8 texels and has the sampler's swizzle
read 0 for the absent channels (`etnaviv_format.c` `get_texture_swiz`).
Here the texture binding carries the store's class only (`GLES_TEXFMT_RGBA8`
and `no_alpha`; for RG16F the RGBA16F class), so the swizzle cannot know;
the channels are kept at 0 where they are written instead:

1. **Which channels.** Inside the draw, the GL core is asked by the
   target's address (`gl::framebuffer::bound_target_absent_channels`, the
   same question the PowerVR's frame asks). It answers for a colour
   attachment of the bound framebuffer, texture or renderbuffer; an
   integer image, an image with all four channels, and an address that is
   no attachment (a mipmap level, the back end's own surfaces) answer 0.
   Only green and blue are taken, and only on an RGBA8888 or an RGBA16F
   surface: green and blue of R8, blue of RG8 and RG16F. RGB8 and RGB16F
   lack alpha only, so nothing changes for them; R16F has a surface of its
   own. Alpha is not this module's (`GlesDraw::target_alpha_bits`).
2. **A draw** leaves them out of the target's COMPONENTS (RT0's
   PE_COLOR_FORMAT, a further target's PE_HALTI5_RT_COLORMASK). That costs
   the OVERWRITE hint, as any masked channel does (`pe_overwrite`), and so
   a read-modify-write of the target.
3. **A clear of one target** writes 0 there: `draw_one` hands the rest of
   the back end a copy of the draw whose clear value has 0 in those
   channels (`narrow_rt::clear_value`). The resolve engine's fill and the
   clear quad both take the value from there, so on RGBA8888 a whole clear
   stays one fill and a scissored one a whole-pixel quad. An RGBA16F clear
   is the quad, whole or scissored: no resolve-engine format has 8-byte
   pixels.
4. **A clear of several targets** has one value for all of them, so the
   narrow target's channels are left out of its COMPONENTS instead, as a
   draw's are.
5. **The state key.** `pe_key` carries what each hardware target lacks
   (`narrow_rt::lacks_of`): the address alone does not say the format, and
   the pixel-engine group of an R8 target must not be skipped as unchanged
   after an RGBA8 target's (nor an RG16F one's after an RGBA16F target's).

A renderbuffer is narrowed the same way. Nothing reads its green and blue
(glReadPixels and glBlitFramebuffer fill the channels it lacks), so its
results do not move.

`tests/gc_narrow_target.rs` pins the words: the COMPONENTS of draws into
R8, RG8, RGB8 and RGBA8 textures and an R8 renderbuffer, the fill value of
whole clears, the quad's clear constants, and two targets drawn one after
the other in one stream. `tests/gc_narrow_rg16f.rs` pins the RGBA16F
store's words: a draw into an RG16F texture writes red and green, without
OVERWRITE (also through two framebuffers that share it, with or without a
depth-stencil renderbuffer beside it, the second draw blended); RGB16F and
RGBA16F keep their masks; a whole or scissored clear of RG16F has red,
green and 0 as the quad's constants, and an RGB16F clear keeps the
application's colour.

## 3. What this does not explain

- **`fbo.color.repeated_clear.blit.tex2d.{r8,rg8}`** fail on the X2 while
  `blit.rbo.{r8,rg8}` and `blit.tex2d.{rgb8,rgba8,r16f}` pass, and the
  V3D and PowerVR builds (which keep the absent channels at 0) pass them.
  The GL core's blit is a CPU copy that decodes the source through its
  format's bits (`blit::decode_float`) and the read-back fills the absent
  channels, so green and blue left in the source cannot reach the result
  by that path alone. Whether this change moves the two rows is the X2
  rerun's question. A host run of the case's sequence (pending clears and
  blits without a glFinish between, a stand-in back end that stores
  clears as the GC does) read the first cell with red and blue swapped
  for every format, RGBA8 included, which the board does not show for
  RGBA8; so that model is not the board's path and settles nothing. What
  would: the X2's QPA echo of the case (result and reference images) to
  see which cells and channels differ.
- The older X2 slices also listed `fbo.color.blend.*`,
  `fbo.render.recreate_color.rbo_*` and the `rbo_` shared-colourbuffer
  rows in this family. They pass on the X2 at `5b091df8` (the
  glReadPixels fill), so they are not this change's.
- An R8, RG8 or RG16F texture drawn beside other targets is narrowed in its own
  hardware target's mask only; the other targets keep their channels. No
  host test pins that yet: the number of draw targets on `gpu-vivante` is
  plan #497's to change.
