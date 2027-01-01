// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The extension list of this build: what `glGetString(GL_EXTENSIONS)` and
//! `glGetStringi` print, and what the shader compiler accepts in
//! `#extension <name> : require`, from one table so the two cannot drift
//! apart. The GL core re-exports each item (`yakogl::gl::state`).

/* The extension list, as one string (glGetString) and one name at a time
 * (glGetStringi). The ES 3.0 core features are not listed: Qt derives them
 * from the version. */
/// Every name here is something this library really does. GL_OES_fbo_render_
/// mipmap is the least obvious: glFramebufferTexture2D takes any level of the
/// chain and the render lands in that level, which is how Qt prefilters a
/// light probe.
/* A slice, not an array of a written-down length. The length was `8` beside
 * nine entries for a while and main did not build; correcting it to 9 fixes
 * that instance and leaves the next one, because the count is a fact about
 * the list that a person has to restate. The compiler counts them now. */
#[doc(hidden)]
pub const ALL_EXTENSION_NAMES: &[&[u8]] = &[
    b"GL_OES_EGL_image\0",
    /* dFdx, dFdy and fwidth in a fragment shader. Advertised because both
     * GPUs really do it, measured rather than assumed: the shipped shader
     * tables hold 39 call sites of the three built-ins on the PowerVR and 19
     * on the GC7000, in sources that all have compiled blob rows. Fourteen
     * PowerVR sources also say `#extension GL_OES_standard_derivatives :
     * require`, and until this line existed the online front end refused them
     * -- correctly, against an extension the implementation did not claim. */
    b"GL_OES_standard_derivatives\0",
    b"GL_OES_compressed_ETC1_RGB8_texture\0",
    b"GL_OES_compressed_ETC2_RGB8_texture\0",
    b"GL_OES_compressed_ETC2_RGBA8_texture\0",
    b"GL_OES_vertex_array_object\0",
    /* glMapBufferOES / glUnmapBufferOES / glGetBufferPointervOES: the whole
     * store mapped write-only, on ES 3.0's mapping (gl/buffer.rs). glmark2's
     * buffer:update-method=map scenes ask for it (scene-buffer.cpp:330-337). */
    b"GL_OES_mapbuffer\0",
    b"GL_OES_fbo_render_mipmap\0",
    /* glTexImage2D / glTexSubImage2D / glCopyTexImage2D take GL_BGRA_EXT as
     * format and as unsized internal format, and such a texture is a colour
     * attachment like any other. NOT GL_EXT_read_format_bgra, which is a
     * separate extension for glReadPixels and is not claimed:
     * GL_IMPLEMENTATION_COLOR_READ_FORMAT stays GL_RGBA, which GL allows. */
    b"GL_EXT_texture_format_BGRA8888\0",
    /* GL_RGB8 and GL_RGBA8 are renderbuffer storage and are colour
     * renderable, and so are RGB / RGBA textures of GL_UNSIGNED_BYTE. That
     * is a statement of what already happens rather than a new capability:
     * every FBO texture and colour renderbuffer here IS RGBA8, whatever
     * smaller format was asked for.
     *
     * It has to be said out loud because ES 2.0 does not say it. dEQP's
     * renderable set for ES 2.0 is RGBA4, RGB5_A1, RGB565 and the matching
     * unsized texture formats; anything else is renderable only if an
     * extension permits it, and fbo.completeness reads GL_EXTENSIONS to
     * decide what to expect. Answering GL_FRAMEBUFFER_COMPLETE for RGBA8
     * while claiming nothing is what it was failing on.
     *
     * The other formats that reach GL_FRAMEBUFFER_COMPLETE here -- R8, RG8,
     * the half-float and sRGB ones -- would each need their own extension
     * named (GL_EXT_texture_rg, GL_EXT_color_buffer_half_float, ...), and
     * naming one commits this GL to everything that extension specifies,
     * not only to the completeness answer. They stay unclaimed until that
     * is measured. */
    b"GL_OES_rgb8_rgba8\0",
    /* Sized internal formats in glTexImage2D. `sized_format` takes every one
     * of them and stores at least the precision asked for: RGBA4, RGB5_A1
     * and RGB565 become RGBA8, which is more, and RGBA8 and RGB8 are exact.
     * ES 2.0 on its own has only the unsized formats, so a suite that asks
     * for GL_RGBA4 as an internal format has to be told this is allowed. */
    b"GL_OES_required_internalformat\0",
    /* R and RG textures. The storage is RGBA8 rather than one or two
     * channels -- an implementation detail -- but what a shader SAMPLES is
     * the extension's contract, and the upload writes exactly that: a RED
     * texel expands to (r, 0, 0, 1) and an RG one to (r, g, 0, 1). */
    b"GL_EXT_texture_rg\0",
    /* Half-float textures and half-float colour buffers. These are real
     * storage classes here, not RGBA8 in disguise: GLES_TEXFMT_RGBA16F and
     * GLES_TEXFMT_R16F have their own texel layouts, GLES_SURF_RGBA16F and
     * GLES_SURF_R16F their own render-target classes, and the clear path a
     * float encoding of its own (`pack_clear_float`).
     *
     * NOT the single-precision pair. GL_OES_texture_float would promise
     * 32-bit texels and `sized_format` stores GL_RGBA32F as halves, so
     * claiming it would be a claim about precision this GL does not have.
     * GL_EXT_sRGB is not claimed either: the ES 3.0 sRGB class
     * (docs/es3/srgb.md) is encoded only where the back end renders it (the
     * PowerVR), and the ES 2.0 report keeps the sRGB names refused, as they
     * always were. */
    b"GL_OES_texture_half_float\0",
    b"GL_EXT_color_buffer_half_float\0",
    /* Colour attachment points 1..GL_MAX_COLOR_ATTACHMENTS_NV (0x8CDF, the
     * same token as GL_MAX_COLOR_ATTACHMENTS): FramebufferTexture2D,
     * FramebufferRenderbuffer and GetFramebufferAttachmentParameteriv take
     * them, and completeness checks every one (framebuffer.rs
     * check_status). Nothing about drawing into them: that is
     * GL_NV_draw_buffers, not claimed (the registry text: "Rendering to color
     * attachments COLOR_ATTACHMENT[1..15]_NV can be activated through the
     * GL_NV_draw_buffers extension"). True on all three GPUs: each has
     * context::max_color_attachments() points (3 today). dEQP-GLES2's completeness tests run their
     * multi-attachment cases only when this is claimed
     * (es2fFboCompletenessTests.cpp:354): 54 were not supported on the Pi 4
     * (records/pi4/record_SW28_FB1_2c87c2e4.txt). */
    b"GL_NV_fbo_color_attachments\0",
    /* glInsertEventMarkerEXT, glPushGroupMarkerEXT, glPopGroupMarkerEXT
     * (below): accepted and ignored. The extension asks nothing more of an
     * implementation that has no debugger to show the markers to, and it
     * forbids errors outright, invalid arguments included. dEQP-GLES2's
     * debug_marker group runs only when this is claimed
     * (es2fDebugMarkerTests.cpp:48). */
    b"GL_EXT_debug_marker\0",
    b"GL_EXT_color_buffer_float\0",
    /* The last ES2_ONLY_NAMES entries: listed only on the ES 2.0 surface
     * (NPOT_EXTENSION and DEPTH_TEXTURE_EXTENSIONS; GL_OES_depth24 with the
     * depth-texture pair), whose core lacks them.
     *
     * GL_OES_texture_npot: a non-power-of-two texture may have a mip chain
     * and wrap with GL_REPEAT or GL_MIRRORED_REPEAT, and glGenerateMipmap
     * builds its chain (ES 2.0 3.7.10's NPOT completeness rule and 3.7.11's
     * glGenerateMipmap error go; texture.rs NPOT_RESTRICTED). glmark2's
     * terrain generates mipmaps of an 800x600 texture and sampled it black
     * without it (RESULTS.md at 275bb1519, 2026-10-04). Where the chain lives
     * is the backend's: the V3D and the GC7000 place every level from the GL
     * core's own offsets and get the whole chain (texture.rs
     * npot_mip_chains); the PowerVR's TPU finds level i+1 by its own
     * power-of-two arithmetic, so a 2D chain there is laid out as the chain
     * of its power-of-two extent, as Mesa's pvr driver lays one out
     * (texture.rs pot_chain_layout). A NPOT cube map on the PowerVR holds
     * its chain packed (texture.rs packed_npot_cube), which the native
     * cube's copy re-lays for the TPU; a stacked-cube program (the native
     * cube off) samples its level 0 alone. */
    b"GL_OES_texture_npot\0",
    /* GL_OES_depth_texture and GL_OES_packed_depth_stencil.
     *
     * GL_OES_depth_texture: glTexImage2D / glTexSubImage2D take
     * GL_DEPTH_COMPONENT with GL_UNSIGNED_SHORT or GL_UNSIGNED_INT on
     * GL_TEXTURE_2D (texture.rs es2_depth_image_error), such a texture is a
     * depth attachment (framebuffer.rs attachment_storage: the render writes
     * the ISP's own depth buffer, keyed by the texture), glGenerateMipmap of
     * one is GL_INVALID_OPERATION, and it samples as (d, d, d, 1)
     * (`GlesTextureBind::depth_luminance`; every GPU swizzles its R32F
     * look-up). GL_OES_packed_depth_stencil: the same for
     * GL_DEPTH_STENCIL_OES / GL_UNSIGNED_INT_24_8_OES textures, which are
     * stencil attachments too (one texture on both points is one packed
     * buffer, draw.rs resolve_ds_storage), and GL_DEPTH24_STENCIL8_OES
     * renderbuffers. dEQP-GLES2 fbo.completeness finds a texture for
     * GL_STENCIL_ATTACHMENT only through this pair
     * (glsFboCompletenessTests.cpp:207): 27 attachment_combinations cases were
     * NotSupported without it.
     *
     * Rendered depth: a render writes depth into the backend's depth/stencil
     * buffer, keyed by the texture (draw.rs ds_identity), and it reaches the
     * texels when the texture is next sampled or written by the CPU
     * (texture::resolve_depth, `backend::depth_resolve`: every GPU reads its
     * D24S8 back on the CPU). The stencil half of a
     * depth-stencil texture is only ever the stencil buffer: sampling one
     * reads "as if the base internal format was DEPTH", its stencil index
     * ignored (OES_packed_depth_stencil).
     *
     * Not done, on either surface: the other direction. Depth or stencil the
     * CPU writes into a texture that is then attached is not loaded into the
     * backend's buffer, which keeps what the last render left there. */
    b"GL_OES_depth_texture\0",
    b"GL_OES_packed_depth_stencil\0",
    /* GL_OES_depth24: GL_DEPTH_COMPONENT24_OES as glRenderbufferStorage's
     * internal format (renderbuffers only; the extension adds no texture
     * format). Claimed because every back end really stores 24 bits of
     * depth for it:
     * - V3D 4.2: one D24S8 `ZsBuf` per depth/stencil object (v3d/backend.rs;
     *   the only other layout is S8, for a stencil half);
     * - V3D 7.1: `fill71::ds_format` gives GL_DEPTH_COMPONENT24 the D24S8
     *   output image format and the DEPTH_24 internal type;
     * - Vivante GC7000: a D24S8 surface (`GC_PE_DEPTH_FORMAT_D24S8`; every
     *   depth format is owned as GLES_TEXFMT_D24S8, framebuffer.rs);
     * - PowerVR: the ISP's packed D24S8 (ZLS_FORMAT_TYPE 24BITINT);
     * - Mali: the attachment pair's linear D24S8 buffer.
     * GL_RENDERBUFFER_DEPTH_SIZE answers 24 (framebuffer.rs
     * renderbuffer_bits). glmark2's off-screen canvas asks for exactly this
     * (canvas-generic.cpp, upstream 22c527cb: a config with 24-bit depth takes
     * GL_DEPTH_COMPONENT24_OES only when the extension is listed, and
     * otherwise has no depth format and runs no scene: c9cd9fdd2,
     * docs/notes/rpi5-deqp-glmark2.md section 7). ES 3.0 has it in core. */
    b"GL_OES_depth24\0",
];
/// GL_EXT_color_buffer_float: R32F, RG32F, RGBA32F, R11F_G11F_B10F (and the
/// 16F formats) colour-renderable. Listed only in an ES 3.0 build with the
/// `color-buffer-float` feature on a back end that draws and reads back every
/// one of them (`backend::color_buffer_float_capable`: true only on the V3D,
/// a `gpu-v3d` build with the `color-buffer-float` feature, whose
/// `FLOAT_RT_FORMATS` hold every float surface; false on the PowerVR, Vivante
/// and Mali back ends and in a build without the feature). Its name sits in
/// [`ALL_EXTENSION_NAMES`] just before the ES 2.0-only tail;
/// [`EXTENSION_NAMES`] leaves it out when unclaimed.
pub(crate) const COLOR_BUFFER_FLOAT_EXTENSION: bool =
    cfg!(feature = "color-buffer-float") && !crate::REPORT_ES2 && crate::backend::color_buffer_float_capable();
/// How many names at the end of the list are the ES 2.0 surface's own:
/// GL_OES_texture_npot, the depth-texture pair and GL_OES_depth24.
const ES2_ONLY_NAMES: usize = 4;
/// GL_OES_texture_npot is claimed on the ES 2.0 surface of every GPU (the
/// list above says how each backend holds the chain); ES 3.0 has it in core.
/// On the GC7000 the claim is the part's: it holds only while the hardware's
/// NON_POWER_OF_TWO bit is set (`vivante::backend::NON_POWER_OF_TWO`, pinned
/// from the etnaviv hwdb entry by tests/vivante_npot.rs). A build for a
/// GC7000 variant without the bit takes the extension out here.
#[doc(hidden)]
#[cfg(feature = "gpu-vivante")]
pub const NPOT_EXTENSION: bool = crate::REPORT_ES2 && crate::gpu::vivante::NON_POWER_OF_TWO;
/// GL_OES_texture_npot is claimed on the ES 2.0 surface of every GPU (the
/// list above says how each backend holds the chain); ES 3.0 has it in core.
#[doc(hidden)]
#[cfg(not(feature = "gpu-vivante"))]
pub const NPOT_EXTENSION: bool = crate::REPORT_ES2;
/// GL_OES_depth_texture and GL_OES_packed_depth_stencil are claimed on the
/// ES 2.0 surface of every GPU. ES 3.0 has them in core (and samples a depth
/// texture as (d, 0, 0, 1), not the extension's luminance). The V3D samples
/// the depth texture's R32F texels at the TMU's 32-bit output (v3d/texture.rs
/// `return_32`, the ret32 sampler variant) and reads its D24S8 back on the
/// CPU (`v3d_depth_resolve`); gl_test case 169 dstex passed on the Pi 4 with
/// it (RESULTS.md at 275bb1519, 2026-10-04).
#[doc(hidden)]
pub const DEPTH_TEXTURE_EXTENSIONS: bool = crate::REPORT_ES2;
/* the ES 2.0-only tail is listed or left out whole. The GC7000's NPOT gate
 * (above) reads the part's hwdb bit; if a build ever finds it clear, this
 * assert is where the tail has to be split so npot can be left out on its
 * own. */
const _: () = assert!(NPOT_EXTENSION == DEPTH_TEXTURE_EXTENSIONS);
/// Names of [`ALL_EXTENSION_NAMES`] this build does not list.
#[doc(hidden)]
pub const UNLISTED_NAMES: usize =
    (if DEPTH_TEXTURE_EXTENSIONS { 0 } else { ES2_ONLY_NAMES }) + (if COLOR_BUFFER_FLOAT_EXTENSION { 0 } else { 1 });
const LISTED_COUNT: usize = ALL_EXTENSION_NAMES.len() - UNLISTED_NAMES;
const LISTED_NAMES: [&[u8]; LISTED_COUNT] = {
    let mut out: [&[u8]; LISTED_COUNT] = [b""; LISTED_COUNT];
    let tail = ALL_EXTENSION_NAMES.len() - ES2_ONLY_NAMES;
    let cbf = tail - 1;
    let (mut i, mut n) = (0, 0);
    while i < ALL_EXTENSION_NAMES.len() {
        let skip = (i >= tail && !DEPTH_TEXTURE_EXTENSIONS) || (i == cbf && !COLOR_BUFFER_FLOAT_EXTENSION);
        if !skip {
            out[n] = ALL_EXTENSION_NAMES[i];
            n += 1;
        }
        i += 1;
    }
    out
};
/// The extension list of this build: [`ALL_EXTENSION_NAMES`] less the
/// ES 2.0-only names and GL_EXT_color_buffer_float where they are not claimed.
#[doc(hidden)]
pub static EXTENSION_NAMES: &[&[u8]] = &LISTED_NAMES;
#[doc(hidden)]
pub const EXTENSION_COUNT: usize = EXTENSION_NAMES.len();

/// Does this implementation advertise `name`?
///
/// The online shader compiler asks this to decide `#extension <name> :
/// require`, so that what the compiler accepts and what
/// `glGetString(GL_EXTENSIONS)` claims cannot drift apart: a shader that
/// requires an extension the implementation does not advertise must fail to
/// compile, and one that requires an advertised extension must not.
#[doc(hidden)]
pub fn advertises(name: &str) -> bool {
    extension_listed(name)
}

/// Is `name` in this build's extension list, the one `glGetString(GL_EXTENSIONS)`
/// prints? For the GL core code that has to follow what the application was
/// told; not gated, every build asks it.
#[doc(hidden)]
pub fn extension_listed(name: &str) -> bool {
    EXTENSION_NAMES.iter().any(|e| e.strip_suffix(b"\0").is_some_and(|e| e == name.as_bytes()))
}
macro_rules! base_extension_string {
    () => {
        "GL_OES_EGL_image GL_OES_standard_derivatives \
GL_OES_compressed_ETC1_RGB8_texture \
GL_OES_compressed_ETC2_RGB8_texture GL_OES_compressed_ETC2_RGBA8_texture \
GL_OES_vertex_array_object GL_OES_mapbuffer GL_OES_fbo_render_mipmap GL_EXT_texture_format_BGRA8888 \
GL_OES_rgb8_rgba8 GL_OES_required_internalformat GL_EXT_texture_rg \
GL_OES_texture_half_float GL_EXT_color_buffer_half_float GL_NV_fbo_color_attachments \
GL_EXT_debug_marker"
    };
}
#[doc(hidden)]
pub const EXTENSION_STRING: &[u8] = if DEPTH_TEXTURE_EXTENSIONS {
    concat!(
        base_extension_string!(),
        " GL_OES_texture_npot GL_OES_depth_texture GL_OES_packed_depth_stencil GL_OES_depth24\0"
    )
    .as_bytes()
} else if COLOR_BUFFER_FLOAT_EXTENSION {
    concat!(base_extension_string!(), " GL_EXT_color_buffer_float\0").as_bytes()
} else {
    concat!(base_extension_string!(), "\0").as_bytes()
};
