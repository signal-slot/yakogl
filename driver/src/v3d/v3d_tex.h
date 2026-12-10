/* SPDX-License-Identifier: MIT */
/*
 * V3D 4.2 textures: the tiled level layout the TMU walks, the texel tiling,
 * and the texture and sampler state records the TMU reads through the P0/P1
 * uniforms (docs/online-shaderc/v3d-backend.md, "M6 textures").
 *
 * After Mesa 26.2.1 (MIT), with the functions each part follows:
 *   v3d_tex_layout      v3d_setup_slices, v3d_get_ub_pad,
 *                       v3d_get_dimension_mpad (gallium/drivers/v3d/v3d_resource.c),
 *                       transcribed: Gallium code, it needs pipe_resource
 *   v3d_tex_store_level, v3d_tex_store_box
 *                       call Mesa's own v3d_store_tiled_image
 *                       (broadcom/common/v3d_tiling.c, vendored unmodified in
 *                       third_party/, compiled by v3d_tiling_mesa.c), except
 *                       for whole UIF blocks of cpp 4, which a walker with
 *                       the same output stores (v3d_tiling_uif.c)
 *   v3d_tex_format_get  the V3D 4.2 format table rows
 *                       (gallium/drivers/v3d/v3dx_format_table.c)
 *   v3d_tex_pack_state  v3d_setup_texture_shader_state's values, packed by
 *                       Mesa's generated TEXTURE_SHADER_STATE packer (v3d_cl.h)
 *                       (gallium/drivers/v3d/v3dx_state.c)
 *   v3d_tex_pack_sampler v3d_upload_sampler_state_variant, SAMPLER_STATE
 *   v3d_tex_p0, v3d_tex_p1 write_tmu_p0, write_tmu_p1
 *                       (gallium/drivers/v3d/v3d_uniforms.c)
 *
 *   Copyright (c) 2014-2017 Broadcom
 *   Copyright (C) 2012 Rob Clark <robclark@freedesktop.org>
 *
 * The cut is what GL ES 2.0 on this backend needs first: 2D, no MSAA,
 * uncompressed (block size 1), and a resource that is never shared (Mesa's
 * uif_top false); then the layered images of ES 2.0 cube maps and ES 3.0 2D
 * arrays (v3d_tex_layer_*), the 3D textures of ES 3.0 (v3d_tex_layout_3d,
 * v3d_tex_slice_offset, v3d_tex_state_from_layout_3d) and its ETC2/EAC
 * formats (v3d_tex_layout_compressed, v3d_tex_*_blocks; the design is
 * docs/notes/v3d-tex-layout-es3.md). Checked against Mesa by
 * tools/v3d/tex_check.c.
 *
 * No OS calls: the caller owns the memory.
 */
#ifndef V3D_TEX_H
#define V3D_TEX_H

#include <stdbool.h>
#include <stdint.h>

#include "v3d_cl.h" /* Mesa's packet enums (wrap and border colour modes) */

/* Mesa's enum v3d_tiling_mode order (v3d_tiling.h); raster is not a TMU
 * layout for a 2D texture, so it is not here. */
enum v3d_tex_tiling {
	V3D_TEX_TILING_LINEARTILE = 1,
	V3D_TEX_TILING_UBLINEAR_1_COLUMN = 2,
	V3D_TEX_TILING_UBLINEAR_2_COLUMN = 3,
	V3D_TEX_TILING_UIF_NO_XOR = 4,
	V3D_TEX_TILING_UIF_XOR = 5,
};

/* 4096x4096 has 13 levels; the state's max level is 4 bits. */
#define V3D_TEX_MAX_LEVELS 15

struct v3d_tex_slice {
	uint32_t offset;        /* from the start of the image */
	uint32_t stride;        /* bytes of one row of the padded level */
	uint32_t padded_height; /* rows of the padded level */
	uint32_t size;          /* stride * padded_height */
	uint32_t ub_pad;        /* UIF block rows of padding (UIF only) */
	enum v3d_tex_tiling tiling;
};

struct v3d_tex_layout {
	uint32_t width, height, levels, cpp;
	uint32_t size; /* bytes of the whole image, level 0 included */
	struct v3d_tex_slice slices[V3D_TEX_MAX_LEVELS];
};

/* The layout of a width x height image with `levels` levels (1 = no mip
 * chain) of `cpp` bytes a texel (1, 2, 4, 8 or 16). False for a size or a
 * count this cut does not lay out. One slice a level: a 2D texture, or one
 * layer of a cube map or an array (v3d_tex_layer_stride). */
bool v3d_tex_layout(uint32_t width, uint32_t height, uint32_t levels, uint32_t cpp,
		    struct v3d_tex_layout *l);

/* The largest block side v3d_tex_layout_compressed takes (ETC2 and EAC are
 * 4 x 4; Mesa's widest ASTC block is 12). */
#define V3D_TEX_MAX_BLOCK_DIM 16

/* The layout of a compressed width x height image (in texels) with `levels`
 * levels, as Mesa's v3d_setup_slices lays out a resource of a compressed
 * format (v3d_resource.c:582-768, rsc->cpp = the block's bytes, :797): the
 * power-of-two padding of the levels from 2 is taken in whole blocks
 * (v3d_get_dimension_mpad with the block, :573-581: a level i >= 2 has
 * ceil((pot_width >> i) / block_w) blocks, so a width of 36 has 4 blocks at
 * level 2, not 3), each level is counted in blocks (:646-647), and from there
 * a block is one texel of `block_bytes` bytes: the tiling choice, the
 * alignment, stride, padded_height and size are v3d_tex_layout's for a
 * level of that many texels of that cpp. l->width and l->height stay in
 * texels, l->cpp is block_bytes. Tile it with the block entry points below
 * (v3d_tex_store_level_blocks, v3d_tex_store_blocks, v3d_tex_load_blocks):
 * the texel ones (v3d_tex_store_level/_box, v3d_tex_load_box) refuse a box
 * that leaves the slice and would read texels as blocks otherwise. False,
 * with `l` untouched, for a block side of 0 or past V3D_TEX_MAX_BLOCK_DIM, a
 * block size other than 8 or 16 bytes (ETC2/EAC), or what v3d_tex_layout
 * refuses. With a 1 x 1 block it would be v3d_tex_layout's layout. */
bool v3d_tex_layout_compressed(uint32_t width, uint32_t height, uint32_t levels, uint32_t block_w,
			       uint32_t block_h, uint32_t block_bytes, struct v3d_tex_layout *l);

/* The layout of a 3D texture width x height x depth with `levels` levels, as
 * Mesa's v3d_setup_slices lays out a PIPE_TEXTURE_3D resource
 * (v3d_resource.c:582-768): each level's slices are tiled by the level's
 * width and height alone, exactly as v3d_tex_layout tiles that level (same
 * stride, padded_height, size and tiling), and a level holds
 * v3d_tex_level_depth(depth, level) slices one `size` after the other
 * (:722), so the levels' offsets and the whole `size` differ from the 2D
 * layout's. `size` is the whole stack (Mesa's rsc->size, :739-755: the
 * level-1 page alignment applies to the level's total, :729-734). With a
 * depth of 1 it is v3d_tex_layout's layout. False, with `l` untouched, for
 * a depth of 0 or 16384 and more (the state's Image Depth is 14 bits), a
 * stack past 32 bits, or what v3d_tex_layout refuses. */
bool v3d_tex_layout_3d(uint32_t width, uint32_t height, uint32_t depth, uint32_t levels,
		       uint32_t cpp, struct v3d_tex_layout *l);

/* The slices Mesa allocates for level `level` of a 3D texture `depth` deep
 * (v3d_setup_slices' level_depth, v3d_resource.c:609-611, :636-639): the
 * depth at level 0; from level 1, u_minify(2 * next_pow2(depth >> 1), level),
 * at least 1 (a depth of 6 has 4 slices at level 1, 2 at level 2). GL fills
 * the first max(depth >> level, 1) of them; the rest are padding. */
uint32_t v3d_tex_level_depth(uint32_t depth, uint32_t level);

/* v3d_layer_offset for a 3D texture (v3d_resource.c:776-777): the offset of
 * slice `slice` of level `level` from the start of the 3D image laid out by
 * v3d_tex_layout_3d with `depth`: slices[level].offset + slice *
 * slices[level].size. To tile it, pass image + slice * slices[level].size to
 * v3d_tex_store_level/_box (which add the level's offset). False, with *out
 * untouched, for a level the layout lacks or a slice at or past
 * v3d_tex_level_depth(depth, level). */
bool v3d_tex_slice_offset(const struct v3d_tex_layout *l, uint32_t level, uint32_t slice,
			  uint32_t depth, uint32_t *out);

/* A 4x multisampled width x height resource as Mesa lays it out: one level
 * of 2 x width by 2 x height, UIF at the top (v3d_resource.c:612-642). The
 * TLB stores and loads it with decimate ALL_SAMPLES. False for a size this
 * cut does not lay out. */
bool v3d_tex_layout_msaa(uint32_t width, uint32_t height, uint32_t cpp, struct v3d_tex_layout *l);

/* Tile one level: `src` holds the level's width x height texels in raster
 * rows `src_stride` bytes apart; `image` is the start of the whole image
 * (the level is written at its slice offset). */
void v3d_tex_store_level(uint8_t *image, const struct v3d_tex_layout *l, uint32_t level,
			 const uint8_t *src, uint32_t src_stride);

/* Tile a w x h box of one level at (x, y), as glTexSubImage2D does (Mesa's
 * v3d_store_tiled_image with a pipe_box): `src` points at the box's first
 * texel, and its rows are `src_stride` bytes apart. Texels outside the box
 * are not touched. False, with nothing written, for a level the layout does
 * not have, a box that does not fit inside the level or inside the level's
 * slice ((x + w) * cpp past the stride or y + h past the padded height: only
 * a compressed layout, whose slice is counted in blocks), or a src_stride
 * shorter than one row of the box. An empty box (w or h 0) inside the level
 * writes nothing and is not an error, as in GL. */
bool v3d_tex_store_box(uint8_t *image, const struct v3d_tex_layout *l, uint32_t level,
		       uint32_t x, uint32_t y, uint32_t w, uint32_t h, const uint8_t *src,
		       uint32_t src_stride);

/* v3d_tex_store_box's walker for a UIF level with cpp 4 (v3d_tiling_uif.c):
 * the w x h box at (x, y) of the level that starts at `level_base`, the same
 * bytes as Mesa's v3d_store_tiled_image. False, with nothing written, unless
 * the slice is UIF (XOR or not), cpp is 4 and x, y, w and h are multiples of
 * 8 (whole UIF blocks); the caller has checked that the box fits the level. */
bool v3d_tex_store_uif4(uint8_t *level_base, const struct v3d_tex_slice *s, uint32_t cpp,
			uint32_t x, uint32_t y, uint32_t w, uint32_t h, const uint8_t *src,
			uint32_t src_stride);

/* The other direction (Mesa's v3d_load_tiled_image): the w x h box of one
 * level at (x, y) of the tiled `image` into raster rows `dst_stride` bytes
 * apart at `dst`. The same refusals as v3d_tex_store_box, nothing written. */
bool v3d_tex_load_box(const uint8_t *image, const struct v3d_tex_layout *l, uint32_t level,
		      uint32_t x, uint32_t y, uint32_t w, uint32_t h, uint8_t *dst,
		      uint32_t dst_stride);

/* Compressed levels (v3d_tex_layout_compressed with the same block_w x
 * block_h): the box is in blocks, a block is one texel of l->cpp bytes, and
 * Mesa's v3d_store_tiled_image / v3d_load_tiled_image move it as such ("our
 * load/store routines work on entire compressed blocks", v3d_resource.c:
 * 320-321). A level's grid is ceil(w_l / block_w) x ceil(h_l / block_h)
 * blocks, w_l and h_l its texel size (u_minify of level 0's): the blocks GL
 * stores; the pot padding Mesa allocates past them (a level >= 2 of a
 * non-power-of-two size) is the caller's to leave alone. The refusals are
 * v3d_tex_store_box's with the grid in blocks (and the slice check), plus a
 * block side of 0 or past V3D_TEX_MAX_BLOCK_DIM; nothing is written. */
bool v3d_tex_level_blocks(const struct v3d_tex_layout *l, uint32_t level, uint32_t block_w,
			  uint32_t block_h, uint32_t *blocks_w, uint32_t *blocks_h);
bool v3d_tex_store_blocks(uint8_t *image, const struct v3d_tex_layout *l, uint32_t level,
			  uint32_t block_w, uint32_t block_h, uint32_t bx, uint32_t by, uint32_t bw,
			  uint32_t bh, const uint8_t *src, uint32_t src_stride);
bool v3d_tex_load_blocks(const uint8_t *image, const struct v3d_tex_layout *l, uint32_t level,
			 uint32_t block_w, uint32_t block_h, uint32_t bx, uint32_t by, uint32_t bw,
			 uint32_t bh, uint8_t *dst, uint32_t dst_stride);
/* The whole grid of one level: `src` holds its blocks in raster rows of
 * ceil(w_l / block_w) blocks, `src_stride` bytes apart. */
bool v3d_tex_store_level_blocks(uint8_t *image, const struct v3d_tex_layout *l, uint32_t level,
				uint32_t block_w, uint32_t block_h, const uint8_t *src,
				uint32_t src_stride);

/* Layered images: a cube map (6 layers, in GL's face order +X, -X, +Y, -Y,
 * +Z, -Z) or an array. Every layer is a whole mip tree laid out by
 * v3d_tex_layout, one after the other, `v3d_tex_layer_stride` bytes apart
 * (Mesa's cube_map_stride, v3d_resource.c:757-764: level 0's end, 64-byte
 * aligned; level 0 is the last and largest slice). The texture state takes
 * depth = the layer count (v3dx_state.c:936-938) and array_stride_64 =
 * stride / 64, which v3d_tex_state_from_layout already sets. To tile level L
 * of layer f, pass image + f * stride to v3d_tex_store_level/_box.
 * v3d_tex_layers_size and v3d_tex_layer_offset return false, and leave *out
 * untouched, for 0 layers, a level or layer out of range, or a size past
 * 32 bits. */
uint32_t v3d_tex_layer_stride(const struct v3d_tex_layout *l);
bool v3d_tex_layers_size(const struct v3d_tex_layout *l, uint32_t layers, uint32_t *out);
/* v3d_layer_offset (v3d_resource.c:771-779): the offset of level `level` of
 * layer `layer` from the start of the layered image. */
bool v3d_tex_layer_offset(const struct v3d_tex_layout *l, uint32_t level, uint32_t layer,
			  uint32_t layers, uint32_t *out);

/* TEXTURE_SHADER_STATE (V3D 4.2, 24 bytes). */
#define V3D_TEX_STATE_BYTES 24
/* Mesa aligns both records to 32 bytes: the P0/P1 uniforms OR their own bits
 * into the address's low bits. */
#define V3D_TEX_RECORD_ALIGN 32

/* Texture Data Formats (Mesa v3d_packet.xml, V3D 4.x): the ones a supported
 * format uses. */
#define V3D_TEXTURE_DATA_FORMAT_R8    0
#define V3D_TEXTURE_DATA_FORMAT_RG8   2
#define V3D_TEXTURE_DATA_FORMAT_RGBA8 4
/* a D24S8 depth/stencil buffer read as its depth: "X low, D high", the
 * depth in bits 31..8 of each word, as the TLB stores it */
#define V3D_TEXTURE_DATA_FORMAT_DEPTH24_X8 24
/* the R32F texels of a depth texture read by a shadow look-up: the TMU
 * applies the sampler's depth compare only to a depth type (Mesa's
 * Z32_FLOAT row, v3dx_format_table.c:152) */
#define V3D_TEXTURE_DATA_FORMAT_DEPTH_COMP32F 23
#define V3D_TEXTURE_DATA_FORMAT_R32F  29
/* the ES 3.0 storage classes (src/core/backend.rs GLES_TEXFMT_*), each the type
 * of Mesa's row for the same memory layout (v3dx_format_table.c) */
#define V3D_TEXTURE_DATA_FORMAT_RGBA8_SNORM 5
#define V3D_TEXTURE_DATA_FORMAT_RGB565      6
#define V3D_TEXTURE_DATA_FORMAT_RGB10_A2    9
#define V3D_TEXTURE_DATA_FORMAT_R16F        16
#define V3D_TEXTURE_DATA_FORMAT_RGBA16F     18
#define V3D_TEXTURE_DATA_FORMAT_R11F_G11F_B10F 19
#define V3D_TEXTURE_DATA_FORMAT_RGB9_E5     20
#define V3D_TEXTURE_DATA_FORMAT_RGBA32F     31
/* ETC2 and EAC (v3d_packet.xml:371-379) */
#define V3D_TEXTURE_DATA_FORMAT_RGB8_ETC2   32
#define V3D_TEXTURE_DATA_FORMAT_RGB8_PUNCHTHROUGH_ALPHA1 33
#define V3D_TEXTURE_DATA_FORMAT_R11_EAC     34
#define V3D_TEXTURE_DATA_FORMAT_SIGNED_R11_EAC 35
#define V3D_TEXTURE_DATA_FORMAT_RG11_EAC    36
#define V3D_TEXTURE_DATA_FORMAT_SIGNED_RG11_EAC 37
#define V3D_TEXTURE_DATA_FORMAT_RGBA8_ETC2_EAC 38
#define V3D_TEXTURE_DATA_FORMAT_RGBA8I      100
#define V3D_TEXTURE_DATA_FORMAT_RGBA8UI     101
#define V3D_TEXTURE_DATA_FORMAT_RGBA16I     106
#define V3D_TEXTURE_DATA_FORMAT_RGBA16UI    107
#define V3D_TEXTURE_DATA_FORMAT_RGBA32I     112
#define V3D_TEXTURE_DATA_FORMAT_RGBA32UI    113
#define V3D_TEXTURE_DATA_FORMAT_RGB10_A2UI  114

/* Swizzle values (the Swizzle fields of TEXTURE_SHADER_STATE). */
#define V3D_SWIZZLE_ZERO  0
#define V3D_SWIZZLE_ONE   1
#define V3D_SWIZZLE_RED   2
#define V3D_SWIZZLE_GREEN 3
#define V3D_SWIZZLE_BLUE  4
#define V3D_SWIZZLE_ALPHA 5

/* The source formats a GL ES 2.0 upload can name, with the GL format/type
 * pair and Mesa's pipe format of the same memory layout, then the GL core's
 * ES 3.0 storage classes (src/core/backend.rs GLES_TEXFMT_*, every one four
 * components wide). RGB8, RGBA4 and RGB5_A1 are refused by
 * v3d_tex_format_get (the GL core stores them as RGBA8), and
 * v3d_tex_format_name names each for the refusal. */
enum v3d_tex_format_id {
	V3D_TEX_FORMAT_RGBA8,   /* RGBA / UNSIGNED_BYTE: R8G8B8A8_UNORM */
	V3D_TEX_FORMAT_BGRA8,   /* BGRA_EXT / UNSIGNED_BYTE: B8G8R8A8_UNORM */
	V3D_TEX_FORMAT_RGB8,    /* RGB / UNSIGNED_BYTE: no 3-byte TMU type */
	V3D_TEX_FORMAT_L8,      /* LUMINANCE / UNSIGNED_BYTE: L8_UNORM */
	V3D_TEX_FORMAT_A8,      /* ALPHA / UNSIGNED_BYTE: A8_UNORM */
	V3D_TEX_FORMAT_L8A8,    /* LUMINANCE_ALPHA / UNSIGNED_BYTE: L8A8_UNORM */
	V3D_TEX_FORMAT_RGB565,  /* RGB / UNSIGNED_SHORT_5_6_5: B5G6R5_UNORM */
	V3D_TEX_FORMAT_RGBA4,   /* RGBA / UNSIGNED_SHORT_4_4_4_4: A4B4G4R4_UNORM */
	V3D_TEX_FORMAT_RGB5_A1, /* RGBA / UNSIGNED_SHORT_5_5_5_1: A1B5G5R5_UNORM */
	V3D_TEX_FORMAT_R32F,    /* a depth texture as the GL core keeps it: R32_FLOAT */
	/* a depth texture sampled from the D24S8 buffer its jobs stored, not
	 * from the GL core's texels: S8_UINT_Z24_UNORM (no GL upload names it) */
	V3D_TEX_FORMAT_D24S8,
	/* the ES 3.0 storage classes */
	V3D_TEX_FORMAT_R16F,       /* R16_FLOAT */
	V3D_TEX_FORMAT_RGBA16F,    /* R16G16B16A16_FLOAT */
	V3D_TEX_FORMAT_R11G11B10F, /* R11G11B10_FLOAT */
	V3D_TEX_FORMAT_RGB9E5,     /* R9G9B9E5_FLOAT */
	V3D_TEX_FORMAT_RGB10A2,    /* R10G10B10A2_UNORM */
	V3D_TEX_FORMAT_RGB10A2UI,  /* R10G10B10A2_UINT */
	V3D_TEX_FORMAT_RGBA8_SNORM, /* R8G8B8A8_SNORM */
	V3D_TEX_FORMAT_RGBA8UI,    /* R8G8B8A8_UINT */
	V3D_TEX_FORMAT_RGBA8I,     /* R8G8B8A8_SINT */
	V3D_TEX_FORMAT_RGBA16UI,   /* R16G16B16A16_UINT */
	V3D_TEX_FORMAT_RGBA16I,    /* R16G16B16A16_SINT */
	V3D_TEX_FORMAT_RGBA32UI,   /* R32G32B32A32_UINT */
	V3D_TEX_FORMAT_RGBA32I,    /* R32G32B32A32_SINT */
	V3D_TEX_FORMAT_RGBA32F,    /* R32G32B32A32_FLOAT */
	/* the ES 3.0 compressed formats, 4x4 blocks (Mesa's pipe names; the
	 * sRGB ones are the linear type with the state's sRGB bit) */
	V3D_TEX_FORMAT_ETC2_RGB8,       /* COMPRESSED_RGB8_ETC2 */
	V3D_TEX_FORMAT_ETC2_SRGB8,      /* COMPRESSED_SRGB8_ETC2 */
	V3D_TEX_FORMAT_ETC2_RGB8A1,     /* COMPRESSED_RGB8_PUNCHTHROUGH_ALPHA1_ETC2 */
	V3D_TEX_FORMAT_ETC2_SRGB8A1,    /* COMPRESSED_SRGB8_PUNCHTHROUGH_ALPHA1_ETC2 */
	V3D_TEX_FORMAT_ETC2_RGBA8,      /* COMPRESSED_RGBA8_ETC2_EAC */
	V3D_TEX_FORMAT_ETC2_SRGBA8,     /* COMPRESSED_SRGB8_ALPHA8_ETC2_EAC */
	V3D_TEX_FORMAT_ETC2_R11_UNORM,  /* COMPRESSED_R11_EAC */
	V3D_TEX_FORMAT_ETC2_R11_SNORM,  /* COMPRESSED_SIGNED_R11_EAC */
	V3D_TEX_FORMAT_ETC2_RG11_UNORM, /* COMPRESSED_RG11_EAC */
	V3D_TEX_FORMAT_ETC2_RG11_SNORM, /* COMPRESSED_SIGNED_RG11_EAC */
	/* a depth texture's R32F texels read by a shadow look-up: Z32_FLOAT,
	 * the TMU's DEPTH_COMP32F (the backend's texture::depth_type) */
	V3D_TEX_FORMAT_Z32F,
	V3D_TEX_FORMAT_COUNT
};

/* What the texture state and the compiler need for one source format: the
 * row of Mesa's format table (gallium/drivers/v3d/v3dx_format_table.c), with
 * the swizzle in TEXTURE_SHADER_STATE's encoding (v3d_translate_pipe_swizzle).
 * The TMU applies the swizzle, so a program always reads R, G, B, A. */
struct v3d_tex_format {
	uint32_t type;        /* V3D_TEXTURE_DATA_FORMAT_* */
	uint32_t cpp;         /* bytes of one texel in memory; of one block
			       * for a compressed format (v3d_tex_format_block) */
	uint8_t swizzle[4];   /* V3D_SWIZZLE_*, for R, G, B, A */
	uint32_t return_size; /* 16: the TMU returns 16-bit pairs (f16, or the
			       * integers of an integer type); 32: 32-bit words */
};

/* False for a format this cut does not support, or an id out of range; `out`
 * is then untouched. */
bool v3d_tex_format_get(enum v3d_tex_format_id id, struct v3d_tex_format *out);
/* The format's block, block_w x block_h texels of `cpp` bytes: 1 x 1 for an
 * uncompressed format, 4 x 4 for ETC2/EAC (util_format_get_blockwidth/
 * height). False, with both untouched, where v3d_tex_format_get is. */
bool v3d_tex_format_block(enum v3d_tex_format_id id, uint32_t *block_w, uint32_t *block_h);
/* True for an sRGB format (util_format_is_srgb): the caller sets the
 * state's `srgb` (v3dx_state.c:1023-1025); its type is the linear row's. */
bool v3d_tex_format_is_srgb(enum v3d_tex_format_id id);
/* The format's name ("RGBA8", ...), or "unknown" for an id out of range. */
const char *v3d_tex_format_name(enum v3d_tex_format_id id);

struct v3d_tex_state {
	/* GPU address of LEVEL 0: the image's address + l.slices[0].offset,
	 * which is not 0 (level 0 comes last, 4 KiB aligned). Mesa's
	 * texture_base_pointer is bo + v3d_layer_offset(prsc, 0, layer)
	 * (v3dx_state.c:958-960, v3d_resource.c:771-779); the TMU finds the
	 * smaller levels below it. Must be 64-byte aligned. */
	uint32_t base;
	uint32_t width, height, depth;
	uint32_t base_level, max_level;
	uint32_t type;       /* V3D_TEXTURE_DATA_FORMAT_* */
	uint8_t swizzle[4];  /* R, G, B, A: V3D_SWIZZLE_* */
	bool srgb;
	/* from the layout's level 0 (v3d_tex_state_from_layout) */
	bool level_0_is_strictly_uif, level_0_xor_enable, extended;
	uint32_t level_0_ub_pad;
	/* Mesa's cube_map_stride / 64, programmed whatever the layer count:
	 * the stride from one layer's mip tree to the next, or for a 3D
	 * texture the stride between two slices of level 0 */
	uint32_t array_stride_64;
};

/* The layout-derived fields, as v3d_setup_texture_shader_state sets them,
 * for a 2D texture, a cube map or an array (array_stride_64 = the tree
 * stride / 64). The caller sets `depth`: 1, 6, or the layer count
 * (v3dx_state.c:937-938). */
void v3d_tex_state_from_layout(struct v3d_tex_state *s, const struct v3d_tex_layout *l);
/* The same for a 3D texture laid out by v3d_tex_layout_3d: array_stride_64 =
 * level 0's slice size / 64 (v3d_resource.c:765-766, v3dx_state.c:961). The
 * caller sets `depth` = the level 0 depth (v3dx_state.c:935-936). */
void v3d_tex_state_from_layout_3d(struct v3d_tex_state *s, const struct v3d_tex_layout *l);
/* False, with `out` untouched, for a record the TMU would read as something
 * else: a type no supported format has (v3d_tex_format_get), a base address
 * that is not 64-byte aligned (flag bits share its low bits), a size, level,
 * swizzle, ub_pad or array stride that does not fit its field, or
 * base_level > max_level. Nothing is masked to fit. */
bool v3d_tex_pack_state(uint8_t out[V3D_TEX_STATE_BYTES], const struct v3d_tex_state *s);

/* SAMPLER_STATE (24 bytes). */
#define V3D_SAMPLER_STATE_BYTES 24

/* V3D_WRAP_MODE_* and V3D_BORDER_COLOR_* are Mesa's "Wrap Mode" and
 * "Border Color Mode" enums (v3d_packet_v42_pack.h, through v3d_cl.h). */

struct v3d_sampler {
	uint32_t wrap_s, wrap_t, wrap_r; /* V3D_WRAP_MODE_* */
	bool min_nearest, mag_nearest;
	bool mip_nearest;  /* !(GL's LINEAR mip filter) */
	bool mip_none;     /* no mip filtering: the LOD is clamped to base */
	float min_lod, max_lod, lod_bias;
	uint32_t border_color_mode; /* V3D_BORDER_COLOR_* */
};

/* False, with `out` untouched, for a wrap other than REPEAT, CLAMP or MIRROR
 * (BORDER needs border colour words this packer does not write), a border
 * colour mode other than 0000, 0001 or 1111, a NaN LOD, or a bias outside
 * the s8.8 field (-128 <= bias < 128). */
bool v3d_tex_pack_sampler(uint8_t out[V3D_SAMPLER_STATE_BYTES], const struct v3d_sampler *s);

/* v3d_tex_pack_sampler plus the depth compare of a shadow sampler. compare_op
 * is GlesTextureBind::compare_op: bits 0-2 the function in GL order (Never,
 * Less, Equal, Lequal, Greater, NotEqual, Gequal, Always), which is the
 * "Depth Compare Function" field's value (bits 4-6 of word 0); bit 3 (fixed
 * depth) does not reach the record; bit 4 set: compare off, the bytes of
 * v3d_tex_pack_sampler. V3D 4.2 has no separate enable bit. False, with `out`
 * untouched, for what v3d_tex_pack_sampler refuses or a compare_op above 0x1f. */
bool v3d_tex_pack_sampler_compare(uint8_t out[V3D_SAMPLER_STATE_BYTES], const struct v3d_sampler *s,
				  uint32_t compare_op);

/* The TMU configuration uniforms, as Mesa's write_tmu_p0 / write_tmu_p1
 * write them (gallium/drivers/v3d/v3d_uniforms.c:151-156, :208-215): the
 * record's address ORed with the low 24 bits of the compiler's uniform data
 * (bits 24..31 are the sampler binding, which the address replaces). The
 * fields are V3D42 TMU_CONFIG_PARAMETER_0 (return words, bits 0..3) and
 * TMU_CONFIG_PARAMETER_1 (output type 32-bit, unnormalised coordinates,
 * per-pixel mask enable: bits 0..2). False, with `out` untouched, for an
 * address that is not V3D_TEX_RECORD_ALIGN aligned or a payload bit outside
 * those fields. */
bool v3d_tex_p0(uint32_t tex_state_addr, uint32_t data, uint32_t *out);
bool v3d_tex_p1(uint32_t sampler_addr, uint32_t data, uint32_t *out);

/* The texture formatting unit (TFU): a job that tiles level 0 of a one-level
 * layout from a raster image in GPU memory. The registers of one job, in
 * struct v3d_tfu_job's order (v3d.h, which writes them). Packed as Mesa's
 * v3dX(tfu) does for V3D 4.2 (gallium/drivers/v3d/v3dx_tfu.c at b739817b,
 * lines 120-176; field positions from broadcom/common/v3d_tfu.h, V3D33_*).
 * The texture data types a job may name (cle/v3d_packet.xml:333-365). */
struct v3d_tex_tfu_job {
	uint32_t icfg, iia, iis, ica, iua, ioa, ios, coef0;
};
#define V3D_TFU_TTYPE_R8 0u
#define V3D_TFU_TTYPE_RG8 2u
#define V3D_TFU_TTYPE_RGBA8 4u
#define V3D_TFU_TTYPE_R16F 16u
#define V3D_TFU_TTYPE_R32F 29u

/* Pack the job that tiles level 0 of `l` from a raster source at GPU
 * address `src_gpu`, rows `src_stride` bytes apart, into the image at GPU
 * address `dst_gpu` (level 0 at its slice offset), with data type `ttype`.
 * False, with `j` untouched, for a layout of more than one level, a stride
 * that is not whole texels or is shorter than a row, a size of 16384 or
 * more, a source address that is not 4-byte aligned (the board measured
 * +0, +4 and +64 from a page, gl_test case 140; nothing narrower), or a
 * destination whose low 6 bits would fall into IOA's format and DIMTW
 * fields. The TFU writes the whole padded slice at the destination. */
bool v3d_tex_tfu_pack(const struct v3d_tex_layout *l, uint32_t ttype, uint32_t src_gpu, uint32_t src_stride,
		      uint32_t dst_gpu, struct v3d_tex_tfu_job *j);

/* Pack the job that generates levels 1 .. levels - 1 of the tiled image at
 * GPU address `image_gpu`, laid out as `l`, from its own level 0, with data
 * type `ttype` (the texture's real type, as Mesa's v3d_generate_mipmap
 * passes the resource's format: RGBA8 for an RGBA8 texture, so the filter
 * averages channels, not bytes). Mesa's v3dX(tfu) with for_mipmap, src ==
 * dst, src_level == base_level == 0 and last_level == levels - 1
 * (gallium/drivers/v3d/v3dx_tfu.c at b739817b): the source is level 0 in its
 * own tiling (ICFG's format field: LINEARTILE 11 + the tiling's distance from
 * LINEARTILE; IIS the padded height in UIF blocks for a UIF source, 0 for
 * LT and UB-linear); NUMMM (ICFG bits 5..) is the levels after the first;
 * IOA is level 0's address with the same tiling in its format field and
 * DIMTW (bit 0) set, which keeps the TFU from writing level 0 over itself
 * and sends the levels it makes to where Mesa's v3d_setup_slices lays them
 * (the layout `l` is, so the TMU finds them); a UIF level 0 carries its
 * padding rows in OPAD (ICFG bits 22..) as v3dx_tfu.c:154-162 does for every
 * UIF destination. False,
 * with `j` untouched, for a layout of one level, a texel size `ttype` does
 * not name (RGBA8 is 4 bytes), a size of 16384 or more, or a level 0 whose
 * address would fall into IOA's low 6 bits. */
bool v3d_tex_tfu_pack_mipmap(const struct v3d_tex_layout *l, uint32_t ttype, uint32_t image_gpu,
			     struct v3d_tex_tfu_job *j);

#endif
