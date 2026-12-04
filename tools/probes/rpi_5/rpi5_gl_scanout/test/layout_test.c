/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * layout_test: rpi5_gl_scanout's frame sizes on the host (G2 of
 * docs/notes/rpi5-gl-scanout.md: "recheck the size figures of section 7"),
 * with the driver's own driver/src/v3d/v3d_frame.c built at V3D_CL_VER 71,
 * and the probe's buffer layout and GPU VA window (src/gl_layout.h).
 * Run by layout_selftest.sh; prints one line per check and
 * "layout_test: N checks, M failed".
 */
#include <stdio.h>

#include <string.h>

#include "v3d_frame.h"
#include "gl_layout.h"
#include "shaders.h"

static unsigned int checks, failed;

static void eq(const char *what, unsigned long got, unsigned long want)
{
	checks++;
	if (got != want) {
		failed++;
		printf("  FAIL  %s: %lu, want %lu\n", what, got, want);
	} else {
		printf("  ok    %s: %lu\n", what, got);
	}
}

static void yes(const char *what, int cond)
{
	checks++;
	if (!cond)
		failed++;
	printf("  %s  %s\n", cond ? "ok  " : "FAIL", what);
}

int main(void)
{
	struct v3d_tiling t;
	uint32_t ta, ts, edge;

	/* one 32 bpp render target, no MSAA: the 7.1 branch of the tile size */
	v3d_frame_tiling_gen(71, GLF_W, GLF_H, 1, false, V3D_INTERNAL_BPP_32, 4, &t);
	v3d_frame_alloc_sizes(&t, 1, GLF_PAGE, &ta, &ts);
	edge = t.tiles_y * t.tile_h - GLF_H;

	/* section 7, "Tiling" */
	eq("tile width", t.tile_w, 64);
	eq("tile height", t.tile_h, 64);
	eq("tiles across (1920/64)", t.tiles_x, 30);
	eq("tiles down (ceil(1080/64))", t.tiles_y, 17);
	eq("supertile width (tiles)", t.supertile_w, 2);
	eq("supertile height (tiles)", t.supertile_h, 2);
	eq("supertiles across", t.frame_w_supertiles, 15);
	eq("supertiles down", t.frame_h_supertiles, 9);
	yes("supertiles at most 256 (15 x 9 = 135)",
	    t.frame_w_supertiles * t.frame_h_supertiles <= 256);
	/* section 7, "Sizes": the hand reading 106496, not tile2's 110592 */
	eq("tile allocation, one draw (bytes)", ta, 106496);
	eq("tile state (bytes, 510 x 256)", ts, 130560);
	/* section 7, "Edge tiles": the last tile row covers 56 picture rows */
	eq("rows of the last tile row inside the picture", t.tile_h - edge, 56);
	eq("edge rows past the picture (1088 - 1080)", edge, 8);

	/* the probe's static arrays and guard rows */
	yes("tile allocation fits GLF_TILE_ALLOC_BYTES", ta <= GLF_TILE_ALLOC_BYTES);
	yes("tile state fits GLF_TILE_STATE_BYTES", ts <= GLF_TILE_STATE_BYTES);
	yes("edge rows stay inside the bottom guard, leaving rows to check",
	    edge < GLF_GUARD_BOT);
	eq("buffer bytes (1104 rows x 7680)", GLF_FB_BYTES, 8478720);
	eq("row 0 offset in a buffer (page aligned)", (GLF_GUARD_TOP * GLF_PITCH) % GLF_PAGE, 0);
	/* section 4, "Open — the GPU VA window": the two buffers alone pass
	 * rpi5_triangle's 16 MiB; 8192 entries map 32 MiB */
	yes("two buffers exceed the 16 MiB of a 4096-entry table",
	    2ul * GLF_FB_BYTES > 4096ul * GLF_PAGE);
	yes("every buffer fits the 8192-entry window", GLF_VA_END <= GLF_PT_ENTRIES * GLF_PAGE);
	/* the frame gl_frame.c builds, on the host: Mesa's shaders, the y0_top
	 * viewport, the lists of GLF_CL_BYTES each (GPU addresses are stand-ins) */
	{
		static uint8_t lists[3][GLF_CL_BYTES];
		struct tri_shaders sh;
		struct v3d_vertex_attr attrs[TRI_SHADER_ATTRS];
		struct v3d_cl bcl, rcl, ind;
		struct v3d_triangle_layout lo;
		const char *first = "";
		uint32_t base = GLF_VA_FIRST;
		bool built;

		tri_shaders_get(&sh);
		sh.fs.code = 0x00200000u;
		sh.vs.code = 0x00200200u;
		sh.cs.code = 0x00200400u;
		for (uint32_t i = 0; i < TRI_SHADER_ATTRS; i++)
			attrs[i] = (struct v3d_vertex_attr){
				.address = 0x00201000u + (i ? 0x30u : 0u),
				.stride = sh.attr_stride[i],
				.components = sh.attr_components[i],
			};
		struct v3d_triangle_frame f = {
			.clear = { .width = GLF_W, .height = GLF_H, .clear_rgba8 = 0xff402010u,
				   .target = 0x00400000u + GLF_GUARD_TOP * GLF_PITCH,
				   .stride = GLF_PITCH, .tile_alloc = 0x00300000u },
			.fs = &sh.fs, .vs = &sh.vs, .cs = &sh.cs,
			.attrs = attrs, .num_attrs = TRI_SHADER_ATTRS, .vertex_count = 3,
		};
		v3d_viewport_gl(0, 0, (float)GLF_W, (float)GLF_H, 0, 1, true, GLF_H, &f.vp);
		v3d_wpos_gl(true, GLF_H, &f.wpos);
		memset(lists, 0, sizeof(lists));
		v3d_cl_init(&bcl, lists[0], base, GLF_CL_BYTES);
		v3d_cl_init(&rcl, lists[1], base + GLF_CL_BYTES, GLF_CL_BYTES);
		v3d_cl_init(&ind, lists[2], base + 2u * GLF_CL_BYTES, GLF_CL_BYTES);
		built = v3d_frame_build_triangle(&f, &bcl, &rcl, &ind, &lo);
		yes("the 1920x1080 triangle frame builds into the 16 KiB lists", built);
		yes("the shader record matches the mesa header",
		    built && tri_shaders_rec_check(&lo.rec, &first) == 0);
		printf("  info  BCL %u RCL %u indirect %u bytes of %u each\n", bcl.used, rcl.used,
		       ind.used, GLF_CL_BYTES);
		/* y0_top: the apex (NDC y +0.75) lands in the top half of memory */
		eq("apex memory row (0.75 * -540 + 540)",
		   (unsigned long)(0.75f * f.vp.scale[1] + f.vp.translate[1]), 135);
	}
	printf("  info  mapped VA 0x%08x..0x%08x of 0x%08x\n", GLF_VA_FIRST, (unsigned)GLF_VA_END,
	       GLF_PT_ENTRIES * GLF_PAGE);
	printf("layout_test: %u checks, %u failed\n", checks, failed);
	return failed ? 1 : 0;
}
