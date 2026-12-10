/* SPDX-License-Identifier: MIT
 *
 * tex_check_mesa_fmt: Mesa's answer for one source format, for tex_check.c.
 * A separate file because Mesa's format table header needs the gallium v3d
 * context headers, which tex_check.c's own packet includes clash with. It
 * is compiled with Mesa's flags for libv3d-v42 (tex_check.c's header has the
 * command) and linked with Mesa's own v3dx_format_table.c (V3D_VERSION=42)
 * and libbroadcom_v3d.a (v3d_translate_pipe_swizzle).
 */
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

#include "util/format/u_format.h"
#include "util/u_math.h"
#include "broadcom/common/v3d_util.h"
#include "v3d_context.h"
#include "v3d_format_table.h"

#include "tex_check_mesa_fmt.h"

/* The pipe format of each name tex_check asks about: the same memory layout
 * as the GL format/type pair v3d_tex.h names for it. */
static enum pipe_format pipe_of(const char *name)
{
	static const struct {
		const char *name;
		enum pipe_format f;
	} map[] = {
		{ "RGBA8", PIPE_FORMAT_R8G8B8A8_UNORM }, { "BGRA8", PIPE_FORMAT_B8G8R8A8_UNORM },
		{ "RGB8", PIPE_FORMAT_R8G8B8_UNORM },    { "L8", PIPE_FORMAT_L8_UNORM },
		{ "A8", PIPE_FORMAT_A8_UNORM },          { "L8A8", PIPE_FORMAT_L8A8_UNORM },
		{ "RGB565", PIPE_FORMAT_B5G6R5_UNORM },  { "RGBA4", PIPE_FORMAT_A4B4G4R4_UNORM },
		{ "RGB5_A1", PIPE_FORMAT_A1B5G5R5_UNORM }, { "R32F", PIPE_FORMAT_R32_FLOAT },
		/* the depth/stencil buffer the jobs store, sampled as its depth */
		{ "D24S8", PIPE_FORMAT_S8_UINT_Z24_UNORM },
		/* the depth types a shadow look-up compares (docs/notes/v3d-shadow.md
		 * (d)): Mesa's rows for Z32_FLOAT (our Z32F row) and Z16_UNORM (no
		 * row of ours: tex_check reads it for the gap check only) */
		{ "Z32F", PIPE_FORMAT_Z32_FLOAT }, { "Z16", PIPE_FORMAT_Z16_UNORM },
		/* the GL core's ES 3.0 storage classes (src/core/backend.rs) */
		{ "R16F", PIPE_FORMAT_R16_FLOAT },
		{ "RGBA16F", PIPE_FORMAT_R16G16B16A16_FLOAT },
		{ "R11G11B10F", PIPE_FORMAT_R11G11B10_FLOAT },
		{ "RGB9E5", PIPE_FORMAT_R9G9B9E5_FLOAT },
		{ "RGB10A2", PIPE_FORMAT_R10G10B10A2_UNORM },
		{ "RGB10A2UI", PIPE_FORMAT_R10G10B10A2_UINT },
		{ "RGBA8_SNORM", PIPE_FORMAT_R8G8B8A8_SNORM },
		{ "RGBA8UI", PIPE_FORMAT_R8G8B8A8_UINT },
		{ "RGBA8I", PIPE_FORMAT_R8G8B8A8_SINT },
		{ "RGBA16UI", PIPE_FORMAT_R16G16B16A16_UINT },
		{ "RGBA16I", PIPE_FORMAT_R16G16B16A16_SINT },
		{ "RGBA32UI", PIPE_FORMAT_R32G32B32A32_UINT },
		{ "RGBA32I", PIPE_FORMAT_R32G32B32A32_SINT },
		{ "RGBA32F", PIPE_FORMAT_R32G32B32A32_FLOAT },
		/* the ES 3.0 compressed formats, by Mesa's own names */
		{ "ETC2_RGB8", PIPE_FORMAT_ETC2_RGB8 },
		{ "ETC2_SRGB8", PIPE_FORMAT_ETC2_SRGB8 },
		{ "ETC2_RGB8A1", PIPE_FORMAT_ETC2_RGB8A1 },
		{ "ETC2_SRGB8A1", PIPE_FORMAT_ETC2_SRGB8A1 },
		{ "ETC2_RGBA8", PIPE_FORMAT_ETC2_RGBA8 },
		{ "ETC2_SRGBA8", PIPE_FORMAT_ETC2_SRGBA8 },
		{ "ETC2_R11_UNORM", PIPE_FORMAT_ETC2_R11_UNORM },
		{ "ETC2_R11_SNORM", PIPE_FORMAT_ETC2_R11_SNORM },
		{ "ETC2_RG11_UNORM", PIPE_FORMAT_ETC2_RG11_UNORM },
		{ "ETC2_RG11_SNORM", PIPE_FORMAT_ETC2_RG11_SNORM },
	};
	for (unsigned i = 0; i < sizeof(map) / sizeof(map[0]); i++)
		if (strcmp(map[i].name, name) == 0)
			return map[i].f;
	return PIPE_FORMAT_NONE;
}

bool mesa_v3d_format(const char *name, struct mesa_fmt *out)
{
	enum pipe_format pf = pipe_of(name);
	memset(out, 0, sizeof(*out));
	if (pf == PIPE_FORMAT_NONE)
		return false;
	out->cpp = util_format_get_blocksize(pf);
	out->block_w = util_format_get_blockwidth(pf);
	out->block_h = util_format_get_blockheight(pf);
	out->srgb = util_format_is_srgb(pf);
	const struct v3d_format *vf = v3d42_get_format_desc(pf);
	/* the table has a row only for a format it can sample (every row's
	 * texture column names a real type) */
	if (!vf)
		return true; /* in_table stays false */
	out->in_table = true;
	out->type = vf->tex_type;
	for (int i = 0; i < 4; i++)
		out->swizzle[i] = v3d_translate_pipe_swizzle(vf->swizzle[i]);
	out->return_size = vf->return_size;
	return true;
}

/* The blocks of level `level` of a w0 x h0 resource of the format, as
 * Mesa's transfers count them (util_format_get_nblocksx/y of u_minify of
 * the level 0 size; v3d_resource.c's transfers move whole blocks,
 * u_box_pixels_to_blocks at :320-321). */
bool mesa_v3d_level_blocks(const char *name, uint32_t w0, uint32_t h0, uint32_t level, uint32_t *bx,
			   uint32_t *by)
{
	enum pipe_format pf = pipe_of(name);
	if (pf == PIPE_FORMAT_NONE)
		return false;
	*bx = util_format_get_nblocksx(pf, u_minify(w0, level));
	*by = util_format_get_nblocksy(pf, u_minify(h0, level));
	return true;
}
