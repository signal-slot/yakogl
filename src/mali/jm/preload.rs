// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The arch-7 frame shaders that load a kept target and depth/stencil
//! buffer into the tile buffers before a frame's draws (a frame that does
//! not clear them): Mesa 26.2.1's `GENX(pan_preload_fb)` for
//! `PAN_ARCH <= 7` (src/gallium/drivers/panfrost/pan_fb_preload.c, `P:`
//! below), which the framebuffer names as pre-frame draw descriptors
//! (`Frame Shader DCDs`, three Draw descriptors: colour at 0, depth/stencil
//! at 1, the post-frame one unused).
//!
//! Each is a Draw over the whole target (`P:1018-1078`): the target (or the
//! depth/stencil buffer, as two textures, its depth and its stencil) read
//! as unnormalised 2D textures through one nearest sampler
//! (`pan_preload_emit_textures`, `pan_preload_emit_sampler`, P:825-956),
//! the rectangle's corners as the one RGB32F varying (P:761-823,
//! P:1300-1319), a Renderer State of the program's with the preload's
//! depth/stencil state and blend (`pan_preload_emit_rsd`, P:196-287;
//! `pan_preload_emit_blend`, P:99-160), the frame's local storage.
//!
//! The programs are the caller's: Mesa builds them in NIR
//! (`pan_preload_get_shader`, P:375-575) and compiles them with
//! `is_blit` (no ATEST when the program writes neither depth nor stencil,
//! src/panfrost/compiler/bifrost/bifrost_nir.c:929-939). The colour one
//! loads its coordinate with an LD_VAR message of two fp32 components,
//! samples a texture a kept target at LOD 0 (`txl`) and stores each through
//! the blend descriptor of its slot; the depth/stencil one samples texture 0's red
//! (depth, Z24X8 replicated) and texture 1's (stencil, X24S8 as uint) and
//! writes depth and stencil from the shader.

use super::super::arena::{Arena, Block};
use super::super::draw::{SampledTexture, TexelLayout, TextureLevel, DEFAULT_LOD_RANGE, MAX_TEXTURE_LEVELS};
use super::super::frame::{FrameError, MAX_COLOUR_TARGETS};
use super::super::genxml::shared::{
    BlendMode, BlendOperandA, BlendOperandB, BlendOperandC, Func, MipmapMode, RgbComponentOrder, StencilOp, WrapMode,
};
use super::super::genxml::v7::{
    Attribute, AttributeBuffer, Blend, Draw, Format, PixelKill, PrePostFrameShaderMode, RendererState, Sampler,
    Texture, Viewport,
};
use super::draw::{blend_off, shader_rsd};
use super::frame::{tile, OpenFrame};
use super::program::Program;
use super::target::TileFormat;
use super::texture;

/// A frame keeps its colour target but no colour preload program was given.
pub const INVALID_PRELOAD: &str =
    "mali jm frame: a frame that keeps its target or depth/stencil buffer needs the preload program of it";

/// The frame shaders of a frame that keeps what its target and
/// depth/stencil buffer hold.
#[derive(Clone, Copy, Debug, Default)]
pub struct Preload<'a> {
    /// The colour preload program of the targets the frame keeps
    /// ([`OpenFrame::kept`]): its texture i the i-th of them, its output the
    /// target's slot.
    pub colour: Option<&'a Program<'a>>,
    /// The depth/stencil preload program: the frame keeps its depth/stencil
    /// buffer, the planes [`Preload::zs_cleared`] does not name.
    pub zs: Option<&'a Program<'a>>,
    /// With `zs`, the planes (depth, stencil) the frame clears instead of
    /// keeping: the program draws back the other one, and the cleared one
    /// starts from its clear value (Mesa's `fb->zs.clear.z` and `.s`,
    /// G/pan_job.c:616-624; `pan_preload_get_key` takes a view only of a
    /// plane it preloads, P:744-760). Both false: both kept.
    pub zs_cleared: [bool; 2],
    /// The GPU is arch 7.2 or later, which has the EARLY_ZS_ALWAYS mode
    /// (P:1225-1236: Mesa takes the minor from the GPU ID).
    pub early_zs_always: bool,
}

/// The depth/stencil buffer's two textures: Z24X8 and X24S8 with v7's
/// replicated-red swizzle (`GENX(pan_texture_swizzle_replicate_x)`,
/// P:858-893; v7 has no RRRR order). Mesa's words from its G31 frames.
const Z_TEXTURE_FORMAT: u32 = Format::Z24X8_UNORM.0 << 12;
const S_TEXTURE_FORMAT: u32 = Format::X24S8.0 << 12 | RgbComponentOrder::GRBA.0;

/// A whole-buffer linear image read as one 2D level.
fn image(gpu: u64, row_stride: u32, width: u32, height: u32, format: u32, swizzle: u32) -> SampledTexture {
    let mut level = [TextureLevel::default(); MAX_TEXTURE_LEVELS];
    level[0] = TextureLevel { gpu, row_stride };
    SampledTexture {
        width,
        height,
        level,
        levels: 1,
        faces: 1,
        array: false,
        volume: false,
        format,
        layout: TexelLayout::Texel32,
        block_bytes: 0,
        swizzle,
        min_nearest: true,
        mag_nearest: true,
        mipmap: MipmapMode::NEAREST,
        wrap_s: WrapMode::CLAMP_TO_EDGE,
        wrap_t: WrapMode::CLAMP_TO_EDGE,
        wrap_r: WrapMode::CLAMP_TO_EDGE,
        lod_range: DEFAULT_LOD_RANGE,
        compare: None,
    }
}

/// The planes (depth, stencil) the depth/stencil program of `p` draws
/// back; none without one.
pub fn zs_planes(p: &Preload) -> [bool; 2] {
    match p.zs {
        Some(_) => [!p.zs_cleared[0], !p.zs_cleared[1]],
        None => [false; 2],
    }
}

/// The modes of the framebuffer's pre-frame shaders 0 (colour) and 1
/// (depth/stencil): colour INTERSECT, ALWAYS when the frame writes any
/// tile clean (`clean_any`: a cleared target or depth/stencil buffer;
/// "forcing clean_tile_writes breaks INTERSECT readbacks",
/// `pan_fix_frame_shader_mode`, L/pan_desc.h:376-384, applied by
/// `GENX(pan_emit_fbd)`, L/pan_desc.c:1390-1393); depth/stencil ALWAYS on
/// a GPU before 7.2 (the builder's draws cover the whole target, Mesa's
/// `always`), EARLY_ZS_ALWAYS from 7.2 (`pan_preload_emit_pre_frame_dcd`,
/// P:1173-1240).
pub fn modes(p: &Preload, clean_any: bool) -> (PrePostFrameShaderMode, PrePostFrameShaderMode) {
    let colour = match (p.colour, clean_any) {
        (None, _) => PrePostFrameShaderMode::NEVER,
        (Some(_), true) => PrePostFrameShaderMode::ALWAYS,
        (Some(_), false) => PrePostFrameShaderMode::INTERSECT,
    };
    let zs = match (p.zs, p.early_zs_always) {
        (None, _) => PrePostFrameShaderMode::NEVER,
        (Some(_), true) => PrePostFrameShaderMode::EARLY_ZS_ALWAYS,
        (Some(_), false) => PrePostFrameShaderMode::ALWAYS,
    };
    (colour, zs)
}

/// The frame's three pre/post-frame Draw descriptors
/// (`pan_preload_fb_alloc_pre_post_dcds`, P:1162-1171), the preloads'
/// filled; `None` when the frame preloads nothing.
pub fn frame_shader_dcds(
    arena: &mut Arena,
    open: &OpenFrame,
    p: &Preload,
    thread_storage: u64,
) -> Result<Option<Block>, FrameError> {
    if p.colour.is_none() && p.zs.is_none() {
        return Ok(None);
    }
    let t = open.target;
    let (w, h) = (t.width as f32, t.height as f32);
    /* the rectangle's corners, x y z w (P:1310-1317) */
    let rect = [0.0, 0.0, 0.0, 1.0, w, 0.0, 0.0, 1.0, 0.0, h, 0.0, 1.0, w, h, 0.0, 1.0f32];
    let mut bytes = [0u8; 64];
    for (b, f) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(rect) {
        *b = f.to_le_bytes();
    }
    let coords = arena.upload(&bytes, 64)?;
    let dcds = arena.alloc(3 * Draw::LENGTH, Draw::ALIGN as u64)?;
    if let (Some(prog), Some(z)) = (p.zs, open.zs) {
        /* the views of the planes it draws back, depth first
         * (`pan_preload_emit_textures`, P:843-956) */
        let planes = zs_planes(p);
        let all = [
            image(z.gpu, z.row_stride, t.width, t.height, Z_TEXTURE_FORMAT, 0),
            image(z.gpu, z.row_stride, t.width, t.height, S_TEXTURE_FORMAT, 0),
        ];
        let mut images = [all[0]; 2];
        let mut n = 0;
        for (k, im) in all.iter().enumerate() {
            if planes[k] {
                images[n] = *im;
                n += 1;
            }
        }
        let d = dcd(arena, open, prog, &images[..n], Some(planes), coords.gpu, thread_storage)?;
        arena.write(dcds, Draw::LENGTH, &d)?;
    }
    if let Some(prog) = p.colour {
        let mut images = [image(0, 0, 0, 0, 0, 0); MAX_COLOUR_TARGETS];
        let mut n = 0;
        for t in open.rts.iter().flatten().filter(|r| r.clear.is_none()).map(|r| r.target) {
            let (format, swizzle) = tile(t.format)?.texture;
            images[n] = image(t.gpu, t.row_stride, t.width, t.height, format, swizzle);
            n += 1;
        }
        let d = dcd(arena, open, prog, &images[..n], None, coords.gpu, thread_storage)?;
        arena.write(dcds, 0, &d)?;
    }
    Ok(Some(dcds))
}

/// One preload's Draw descriptor (`pan_preload_emit_dcd`, P:1018-1078);
/// `zs` the planes a depth/stencil program draws back.
fn dcd(
    arena: &mut Arena,
    open: &OpenFrame,
    prog: &Program,
    images: &[SampledTexture],
    zs: Option<[bool; 2]>,
    coords: u64,
    thread_storage: u64,
) -> Result<[u8; Draw::LENGTH], FrameError> {
    let t = open.target;
    /* the textures (P:843-956) */
    let table = arena.alloc(Texture::LENGTH * images.len(), Texture::ALIGN as u64)?;
    for (i, im) in images.iter().enumerate() {
        let s = arena.upload(&texture::surface(im, 0, 0).pack()?, 64)?;
        let tex = Texture { normalize_coordinates: false, ..texture::texture(im, s.gpu) };
        arena.write(table, i * Texture::LENGTH, &tex.pack()?)?;
    }
    /* one nearest, unnormalised sampler (P:825-841); the program's sampler
     * count names as many, all this one (Mesa allocates one while the
     * depth/stencil program counts two: the walk reads past it) */
    let sampler = Sampler {
        minify_nearest: true,
        magnify_nearest: true,
        normalized_coordinates: false,
        seamless_cube_map: false,
        ..Sampler::default()
    };
    let n = prog.info.sampler_count.max(1) as usize;
    let samplers = arena.alloc(Sampler::LENGTH * n, Sampler::ALIGN as u64)?;
    for i in 0..n {
        arena.write(samplers, i * Sampler::LENGTH, &sampler.pack()?)?;
    }
    /* the coordinate varying and its buffer, with Bifrost's empty one that
     * ends prefetching (P:761-823) */
    let varying = Attribute {
        buffer_index: 0,
        /* `offset_enable` only below arch 6 */
        offset_enable: false,
        format: Format::RGB32F.0 << 12 | RgbComponentOrder::RGB1.0,
        ..Attribute::default()
    };
    let varyings = arena.upload(&varying.pack()?, Attribute::ALIGN as u64)?;
    let buffers = arena.alloc(2 * AttributeBuffer::LENGTH, AttributeBuffer::ALIGN as u64)?;
    let b0 = AttributeBuffer { pointer: coords, stride: 16, size: 64, ..AttributeBuffer::default() };
    arena.write(buffers, 0, &b0.pack()?)?;
    arena.write(buffers, AttributeBuffer::LENGTH, &AttributeBuffer::default().pack()?)?;
    /* the whole target, its extent on 32-pixel tiles (P:1046-1057) */
    let vp = Viewport {
        scissor_minimum_x: 0,
        scissor_minimum_y: 0,
        scissor_maximum_x: t.width.next_multiple_of(32).min(t.width) - 1,
        scissor_maximum_y: t.height.next_multiple_of(32).min(t.height) - 1,
        ..Viewport::default()
    };
    let viewport = arena.upload(&vp.pack()?, Viewport::ALIGN as u64)?;
    /* a Blend a slot; the depth/stencil program's views name no colour
     * target, and one that is off is there all the same
     * (`pan_preload_emit_blends`, `MAX2(views->rt_count, 1)`) */
    let slots = if zs.is_some() { 1 } else { open.rt_count.max(1) };
    let state = arena.alloc(RendererState::LENGTH + Blend::LENGTH * slots, 64)?;
    arena.write(state, 0, &rsd(prog, zs).pack()?)?;
    for (i, rt) in open.rts[..slots].iter().enumerate() {
        let kept = rt.filter(|r| zs.is_none() && r.clear.is_none());
        let b = match kept {
            Some(r) => blend(prog, i, &tile(r.target.format)?)?,
            None => blend_off()?,
        };
        arena.write(state, RendererState::LENGTH + Blend::LENGTH * i, &b)?;
    }
    let d = Draw {
        four_components_per_vertex: true,
        draw_descriptor_is_64b: true,
        clean_fragment_write: true,
        instance_size: 1,
        instance_primitive_size: 1,
        position: coords,
        textures: table.gpu,
        samplers: samplers.gpu,
        state: state.gpu,
        varyings: varyings.gpu,
        varying_buffers: buffers.gpu,
        viewport: viewport.gpu,
        thread_storage,
        ..Draw::default()
    };
    Ok(d.pack()?)
}

/// The preload's Renderer State (`pan_preload_emit_rsd`, P:196-251): the
/// program's, every sample, depth written (always passing) when it draws
/// the depth back, stencil replaced when it draws the stencil back (`zs`,
/// Mesa's `views->z` and `views->s`); Z/S forced late for the
/// depth/stencil program, early for the colour one ("Skipping ATEST
/// requires forcing Z/S"), and only the colour one may kill.
fn rsd(prog: &Program, planes: Option<[bool; 2]>) -> RendererState {
    let zs = planes.is_some();
    let [z, s] = planes.unwrap_or([false; 2]);
    let mut r = shader_rsd(prog);
    r.multisample_misc.sample_mask = 0xffff;
    r.multisample_misc.depth_write_mask = z;
    r.multisample_misc.depth_function = Func::ALWAYS;
    r.stencil_mask_misc.stencil_enable = s;
    r.stencil_mask_misc.stencil_mask_front = 0xff;
    r.stencil_mask_misc.stencil_mask_back = 0xff;
    r.stencil_front.compare_function = Func::ALWAYS;
    r.stencil_front.stencil_fail = StencilOp::REPLACE;
    r.stencil_front.depth_fail = StencilOp::REPLACE;
    r.stencil_front.depth_pass = StencilOp::REPLACE;
    r.stencil_front.mask = 0xff;
    r.stencil_back = r.stencil_front;
    let kill = if zs { PixelKill::FORCE_LATE } else { PixelKill::FORCE_EARLY };
    r.properties.zs_update_operation = kill;
    r.properties.pixel_kill_operation = kill;
    r.properties.allow_forward_pixel_to_kill = !zs;
    r
}

/// The Blend descriptor of the kept target of slot `rt`
/// (`pan_preload_emit_blend`, P:99-160; one the program does not draw back
/// is off): opaque, the source as it is, every channel, the target's tile
/// buffer format undithered and the program's register format.
fn blend(prog: &Program, rt: usize, f: &TileFormat) -> Result<[u8; 16], FrameError> {
    let mut b = Blend { enable: true, srgb: f.srgb, round_to_fb_precision: true, ..Blend::default() };
    b.internal.mode = BlendMode::OPAQUE;
    b.equation.rgb.a = BlendOperandA::SRC;
    b.equation.rgb.b = BlendOperandB::SRC;
    b.equation.rgb.c = BlendOperandC::ZERO;
    b.equation.alpha = b.equation.rgb;
    b.equation.color_mask = 0xf;
    b.internal.fixed_function.num_comps = 4;
    b.internal.fixed_function.rt = rt as u32;
    b.internal.fixed_function.conversion.memory_format = f.blend[0];
    b.internal.fixed_function.conversion.register_format = prog.info.blend_types[rt];
    Ok(b.pack()?)
}
