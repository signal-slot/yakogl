/* SPDX-License-Identifier: Apache-2.0 */
/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */
/*
 * gl_frame.c: the V3D 7.1 half of rpi5_gl_scanout (G2 of
 * docs/notes/rpi5-gl-scanout.md, sections 4, 5 and 7).
 *
 * The GPU is brought up exactly as rpi5_triangle does it (M1 the clock through
 * the mailbox, power-on, identity; M2 one page table, the MMU on), and every
 * frame is rpi5_triangle's clear-then-triangle job (v3d_frame_build_triangle,
 * v3d_frame.c + v3d_frame71_tri.c at V3D_CL_VER 71, Mesa's shaders from
 * rpi5_triangle/src/shaders.c) at the firmware's 1920x1080, rendered straight
 * into one of the two plane buffers. Differences from the triangle, each the
 * note's:
 *
 *   - the GPU VA window (section 4, "Open"): the two buffers alone are
 *     16957440 bytes, more than the triangle's 16 MiB window, so the page
 *     table has PT_ENTRIES 8192 entries (32 MiB of VA from VA 0, everything
 *     mapped from VA_FIRST 1 MiB) and maps both buffers once, at init;
 *   - the viewport is Mesa's y0_top path (section 7, "Y"):
 *     v3d_viewport_gl(.., y0_top = true, 1080, ..) and v3d_wpos_gl(true, 1080),
 *     so that GL's top row lands in memory row 0, the row the HVS shows at
 *     the top; the read-back computes its expected shape through the same
 *     viewport, and the orientation line says where the apex landed;
 *   - the sizes come from v3d_frame_tiling_gen / v3d_frame_alloc_sizes at
 *     1920x1080 (section 7: 64x64 tiles, 30x17, supertiles 2x2 = 15x9, tile
 *     state 130560, tile allocation 106496 for one draw), printed before use
 *     and refused when a static array is too small;
 *   - guard rows (section 4): GUARD_TOP rows above row 0 and GUARD_BOT below
 *     row 1079. The last tile row covers 1080..1087 (1088 - 1080 = 8 rows past
 *     the picture): those rows are printed as a record ("edge rows"; whether
 *     the store writes a partial tile row whole, section 7 "Edge tiles"), the
 *     rows past them and the top rows must not change. GUARD_TOP is 8 rows,
 *     61440 bytes = 15 pages, so that row 0 (the plane's fetch address) is
 *     page aligned like rpi5_scanout32's buffers;
 *   - each frame clears to its own colour (CLEARS[], by frame number), so a
 *     read-back tells frame n from the frame two before it in the same buffer.
 *
 * The frame's contents are chosen at build time (CMake RPI5_GL_SCANOUT_FRAME,
 * the compile option RPI5_GL_SCANOUT_TEXTURED):
 *
 *   - triangle (the default, RPI5_GL_SCANOUT_TEXTURED 0): rpi5_triangle's
 *     job as above, read back by tri_check.h;
 *   - textured (RPI5_GL_SCANOUT_TEXTURED 1): rpi5_tex's T1 draw, board-proven
 *     there at 64x64 (its tex2d program of our 7.1 compiler, rpi5_tex's
 *     src/shaders_ours.h; the 64x64 RGBA8 texture of rpi5_tfu's pattern
 *     tiled by v3d_tex.c; v3d_tex71.c's records, NEAREST, wrap REPEAT; the
 *     FS's TMU P0/P1 words resolved to constants as rpi5_tex does), here as
 *     one quad over the plane's middle: x 480..1439, memory rows 270..809
 *     (NDC +-0.5 through the same y0_top viewport), u 0..1 and t 0..15/16 so
 *     that each texel is exactly 15 px wide and 9 rows tall and texel rows
 *     0..59 show, row 0 at the bottom (GL's t = 0). No pixel centre lies on
 *     a texel or quad edge, so every pixel has one expected value: inside
 *     the quad its texel, outside the clear. The read-back compares every
 *     pixel at TEX_TOL, the same compare with the texel rows upside down
 *     gives the orientation, and six pixel lines print the bytes read and
 *     wanted at fixed points (four texels, two clear corners), which
 *     verdicts.sh recomputes on its own.
 *
 * Cache steps (section 5): before the job every range it reads or writes,
 * the target included, is flushed and invalidated (the triangle's clean());
 * after it v3d_caches_clean; before the read-back the target is
 * invalidated. A failing cache call ends the frame as not done.
 */
#include <zephyr/kernel.h>
#include <zephyr/cache.h>
#include <zephyr/kernel/internal/mm.h>
#include <zephyr/sys/device_mmio.h>
#include <zephyr/sys/printk.h>

#include <errno.h>
#include <string.h>

#include "v3d.h"
#include "v3d_regs.h"
#include "v3d_frame.h"
#include "rpi_mbox.h"
#include "tri_check.h"
#include "shaders.h"

#include "gl_frame.h"

#ifndef RPI5_GL_SCANOUT_TEXTURED
#define RPI5_GL_SCANOUT_TEXTURED 0
#endif

#if RPI5_GL_SCANOUT_TEXTURED
#include "v3d_tex.h"
#include "v3d_tex71.h"
#include "shaders_ours.h" /* rpi5_tex's tex2d program (our 7.1 compiler) */

/* the texture: rpi5_tex's T1 (64x64 RGBA8, one level, Mesa's layout) */
#define TEX_W     64u
#define TEX_H     64u
#define TEX_BYTES (32u * 1024u)
#define TEX_TOL   1u /* the TMU's 16-bit return and the RGBA8 store (rpi5_tex) */
/* the quad, in memory rows (row 0 at the top) and columns: NDC x and y +-0.5 */
#define TQ_X0       480u
#define TQ_X1       1440u
#define TQ_Y0       270u
#define TQ_Y1       810u
#define TQ_PX_X     15u /* columns per texel */
#define TQ_PX_Y     9u  /* rows per texel */
#define TQ_TEX_ROWS 60u /* texel rows shown: t runs 0..TQ_TEX_ROWS / TEX_H */
#define TQ_UV       0x100u /* the uv attribute's offset in the vertex buffer */
#define NELEM(a)    (sizeof(a) / sizeof((a)[0]))

_Static_assert(TQ_X1 - TQ_X0 == TEX_W * TQ_PX_X, "a texel is TQ_PX_X columns");
_Static_assert(TQ_Y1 - TQ_Y0 == TQ_TEX_ROWS * TQ_PX_Y, "a texel is TQ_PX_Y rows");
_Static_assert(TQ_X0 * 4u == GLF_W && TQ_Y0 * 4u == GLF_H, "the quad is NDC +-0.5");
_Static_assert(GLF_VA_END + TEX_BYTES + GLF_PAGE <= GLF_PT_ENTRIES * GLF_PAGE,
	       "the texture and its records fit the GPU VA window");
#endif

#define PFX  "rpi5_gl_scanout: "
#define PAGE             GLF_PAGE
#define PT_ENTRIES       GLF_PT_ENTRIES
#define VA_FIRST         GLF_VA_FIRST
#define GUARD_TOP        GLF_GUARD_TOP
#define GUARD_BOT        GLF_GUARD_BOT
#define FB_ROWS          GLF_FB_ROWS
#define FB_BYTES         GLF_FB_BYTES
#define CL_BYTES         GLF_CL_BYTES
#define CODE_SLOT        0x200u /* FS, VS, CS each at a 512-byte slot of the code page */
#define TILE_ALLOC_BYTES GLF_TILE_ALLOC_BYTES
#define TILE_STATE_BYTES GLF_TILE_STATE_BYTES
#define OVERFLOW_BYTES   GLF_OVERFLOW_BYTES

#define SENTINEL_BYTE 0x5au /* the picture rows: the clear must replace every byte */
#define GUARD_BYTE    0xa5u /* the guard rows: the GPU must not touch them */
#define TOL           3u
#define MARGIN        1.0f
#define WAIT_US       1000000u

/* registers v3d_regs.h has no name for (rpi5_triangle's) */
#define CORE_GMP_STATUS_71 0x00600
#define CORE_GMP_VIO_71    0x00608

/* rpi5_triangle's triangle (gl_ref.py, tools/v3d/frame_check.c
 * TRI71_VERTICES): three vec4 positions, then three vec4 colours. The apex
 * (vertex 2, NDC y = +0.75) is the top of the picture in GL. */
#if !RPI5_GL_SCANOUT_TEXTURED
#define COLOR_OFFSET 0x30u
static const float VERTICES[24] = {
	-0.75f, -0.75f, 0.0f, 1.0f, 0.75f, -0.75f, 0.0f, 1.0f, 0.0f, 0.75f, 0.0f, 1.0f,
	1.0f,   0.0f,   0.0f, 1.0f, 0.0f,  1.0f,   0.0f, 1.0f, 0.0f, 0.0f,  1.0f, 1.0f,
};
#endif

/* One clear colour per frame, R in the low byte (R8G8B8A8_UNORM), dark so
 * that none is near a vertex colour; frame n uses CLEARS[(n - 1) % 8]. */
#define NCLEARS 8u
static const uint32_t CLEARS[NCLEARS] = {
	0xff402010u, 0xff104020u, 0xff201040u, 0xff404040u,
	0xff602030u, 0xff306020u, 0xff203060u, 0xff505010u,
};

static uint32_t pt[PT_ENTRIES] __aligned(PAGE);
static uint8_t scratch[PAGE] __aligned(PAGE);
static uint8_t cls[3][CL_BYTES] __aligned(PAGE); /* binning, render, indirect */
static uint8_t code[GLF_CODE_BYTES] __aligned(PAGE);
static uint8_t vertex[GLF_VERTEX_BYTES] __aligned(PAGE);
static uint8_t tile_alloc[TILE_ALLOC_BYTES] __aligned(PAGE);
static uint8_t tile_state[TILE_STATE_BYTES] __aligned(PAGE);
static uint8_t overflow[OVERFLOW_BYTES] __aligned(PAGE);
static uint8_t fb[2][FB_BYTES] __aligned(PAGE);

static struct v3d_regs r = { .soc = V3D_SOC_BCM2712 };
static struct v3d_identity id;
#if !RPI5_GL_SCANOUT_TEXTURED
static struct tri_shaders sh;
static struct v3d_vertex_attr attrs[TRI_SHADER_ATTRS];
#endif
static struct v3d_tiling tiling;
static uint32_t ta_size, ts_size, edge_rows;
static uint32_t va_next = VA_FIRST;
static uint32_t va_cl[3], va_code, va_vtx, va_ta, va_ts, va_ov, va_fb[2];
static bool ready;

#if RPI5_GL_SCANOUT_TEXTURED
static uint8_t tex[TEX_BYTES] __aligned(PAGE);
/* the texture record at 0x00, the sampler at 0x20 (V3D_TEX71_RECORD_ALIGN) */
static uint8_t recs[PAGE] __aligned(PAGE);
static uint32_t texels[TEX_W * TEX_H]; /* CPU only: the source texels */
static uint32_t va_tex, va_recs;
static struct v3d_fs_prog tfs;
static struct v3d_vs_prog tvs, tcs;
static struct v3d_uniform tfs_uni[8]; /* the FS stream, TMU words resolved */
static struct v3d_vertex_attr tattrs[RPI5_TEX_TEX2D_ATTRS];
#endif

static uint32_t gpu_map(void *cpu, uint32_t bytes)
{
	uint32_t va = va_next;
	uint64_t pa = k_mem_phys_addr(cpu);
	int rc = v3d_pte_map(pt, PT_ENTRIES, va, pa, bytes, true);

	if (rc) {
		printk(PFX "gpu_map: refused %u bytes at PA 0x%llx (VA 0x%08x): %d\n", bytes,
		       (unsigned long long)pa, va, rc);
		return 0;
	}
	va_next = va + ROUND_UP(bytes, PAGE);
	return va;
}

static int clean(void *p, size_t bytes, const char *name)
{
	int rc = sys_cache_data_flush_and_invd_range(p, bytes);

	if (rc)
		printk(PFX "cache clean of %s (%u bytes): %d\n", name, (unsigned int)bytes, rc);
	return rc;
}

static int clock_set(void *ctx, bool on)
{
	ARG_UNUSED(ctx);
	return rpi_clock_state(RPI_FW_CLK_V3D, on);
}

#if !RPI5_GL_SCANOUT_TEXTURED
static uint8_t unorm8(float v)
{
	return v <= 0.0f ? 0u : v >= 1.0f ? 255u : (uint8_t)(v * 255.0f + 0.5f);
}
#endif

static void print_stall(unsigned int n, const char *step, const struct v3d_stall *st)
{
	uint64_t vio = (uint64_t)st->mmu_vio_addr << (id.va_width > 32 ? id.va_width - 32 : 0);

	printk(PFX "frame %u %s: core_sts 0x%08x hub_sts 0x%08x ct0 0x%08x..0x%08x ct1 0x%08x..0x%08x\n",
	       n, step, st->core_int_sts, st->hub_int_sts, st->ct0ca, st->ct0ra, st->ct1ca, st->ct1ra);
	printk(PFX "frame %u %s: err_stat 0x%08x mmu_ctl 0x%08x vio_addr 0x%08x (VA 0x%09llx) vio_id 0x%08x "
	       "GMP_STATUS 0x%08x GMP_VIO_ADDR 0x%08x\n",
	       n, step, st->err_stat, st->mmu_ctl, st->mmu_vio_addr, (unsigned long long)vio,
	       st->mmu_vio_id, sys_read32(r.core + CORE_GMP_STATUS_71),
	       sys_read32(r.core + CORE_GMP_VIO_71));
}

#if RPI5_GL_SCANOUT_TEXTURED
static uint32_t rd32le(const uint8_t *p)
{
	return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
}

/* rpi5_tex's T1 texel pattern (rpi5_tfu's): every channel moves with x or y,
 * so a transposed, shifted, flipped or channel-swapped look-up shows */
static uint32_t tex_pattern(uint32_t x, uint32_t y)
{
	uint32_t rr = x * 4u + 2u, gg = y * 4u + 1u, bb = ((x ^ y) * 4u) & 0xffu;
	uint32_t aa = 0xffu - (x + y) * 2u;

	return rr | gg << 8 | bb << 16 | aa << 24;
}

/* What pixel (x, memory row y) of the picture must hold: inside the quad
 * the texel it samples (texel row 0 at the quad's bottom, memory rows
 * 801..809; `flipped` reads the rows the other way up), outside it the
 * frame's clear. */
static uint32_t tex_want(uint32_t x, uint32_t y, bool flipped, uint32_t clear)
{
	if (x < TQ_X0 || x >= TQ_X1 || y < TQ_Y0 || y >= TQ_Y1)
		return clear;
	uint32_t tx = (x - TQ_X0) / TQ_PX_X;
	uint32_t ty = flipped ? (y - TQ_Y0) / TQ_PX_Y : (TQ_Y1 - 1u - y) / TQ_PX_Y;

	return tex_pattern(tx, ty);
}

/* The texture tiled to Mesa's layout, its records, the FS's TMU words, the
 * quad's vertices. One line, and 0 when every step passed. */
static int tex_init(void)
{
	struct v3d_tex_layout l;

	if (!v3d_tex_layout(TEX_W, TEX_H, 1, 4, &l) || l.size > TEX_BYTES) {
		printk(PFX "G2 texture: layout refused or over %u bytes\n", TEX_BYTES);
		return -E2BIG;
	}
	for (uint32_t y = 0; y < TEX_H; y++)
		for (uint32_t x = 0; x < TEX_W; x++)
			texels[y * TEX_W + x] = tex_pattern(x, y);
	memset(tex, GUARD_BYTE, sizeof(tex));
	v3d_tex_store_level(tex, &l, 0, (const uint8_t *)texels, TEX_W * 4u);

	struct v3d_tex71_state s = { 0 };

	v3d_tex71_state_from_layout(&s, &l);
	s.base = va_tex + l.slices[0].offset;
	s.width = TEX_W;
	s.height = TEX_H;
	s.depth = 1;
	s.type = V3D_TEXTURE_DATA_FORMAT_RGBA8;
	s.swizzle[0] = V3D_SWIZZLE_RED;
	s.swizzle[1] = V3D_SWIZZLE_GREEN;
	s.swizzle[2] = V3D_SWIZZLE_BLUE;
	s.swizzle[3] = V3D_SWIZZLE_ALPHA;
	s.transfer_func = V3D_TEX71_TRANSFER_NONE;
	struct v3d_tex71_sampler sm = {
		.wrap_s = V3D_TEX71_WRAP_REPEAT,
		.wrap_t = V3D_TEX71_WRAP_REPEAT,
		.wrap_r = V3D_TEX71_WRAP_REPEAT,
		.min_nearest = true,
		.mag_nearest = true,
		.mip_nearest = true,
		.mip_none = true,
		.min_lod = 0.0f,
		.max_lod = 1000.0f,
	};
	memset(recs, 0, sizeof(recs));
	if (!v3d_tex71_pack_state(recs + 0x00, &s) || !v3d_tex71_pack_sampler(recs + 0x20, &sm)) {
		printk(PFX "G2 texture: v3d_tex71 refused the records\n");
		return -EINVAL;
	}

	/* the FS's TMU words (contents 40/41, data = binding << 24 | the packed
	 * bits) turned into constants with the records' addresses, as rpi5_tex */
	if (tfs.num_uniforms > NELEM(tfs_uni)) {
		printk(PFX "G2 texture: the FS has %u uniforms\n", tfs.num_uniforms);
		return -E2BIG;
	}
	for (uint32_t i = 0; i < tfs.num_uniforms; i++) {
		struct v3d_uniform u = tfs.uniforms[i];
		uint32_t v;

		if (u.contents == 40u || u.contents == 41u) {
			bool ok = u.contents == 40u ? v3d_tex_p0(va_recs + 0x00, u.data, &v)
						    : v3d_tex_p1(va_recs + 0x20, u.data, &v);

			if (!ok || (u.data >> 24) != 0u) {
				printk(PFX "G2 texture: FS uniform %u (contents %u data 0x%08x) refused\n",
				       i, u.contents, u.data);
				return -EINVAL;
			}
			u = (struct v3d_uniform){ .contents = V3D_QUNIFORM_CONSTANT, .data = v };
		}
		tfs_uni[i] = u;
	}
	tfs.uniforms = tfs_uni;

	/* the quad: two triangles, vec4 positions at 0, vec2 uv at TQ_UV; u runs
	 * 0..1 across, t 0..TQ_TEX_ROWS / TEX_H from the bottom (NDC y -0.5) up */
	static const int8_t corner[6][2] = { { -1, -1 }, { 1, -1 }, { 1, 1 },
					     { -1, -1 }, { 1, 1 },  { -1, 1 } };
	float *pos = (float *)vertex, *uv = (float *)(vertex + TQ_UV);

	for (int v = 0; v < 6; v++) {
		pos[v * 4 + 0] = 0.5f * (float)corner[v][0];
		pos[v * 4 + 1] = 0.5f * (float)corner[v][1];
		pos[v * 4 + 2] = 0.0f;
		pos[v * 4 + 3] = 1.0f;
		uv[v * 2 + 0] = corner[v][0] > 0 ? 1.0f : 0.0f;
		uv[v * 2 + 1] = corner[v][1] > 0 ? (float)TQ_TEX_ROWS / (float)TEX_H : 0.0f;
	}
	const uint32_t comps[RPI5_TEX_TEX2D_ATTRS] = { 4, 2 }, offs[RPI5_TEX_TEX2D_ATTRS] = { 0, TQ_UV },
		       strides[RPI5_TEX_TEX2D_ATTRS] = { 16, 8 };

	for (uint32_t i = 0; i < RPI5_TEX_TEX2D_ATTRS; i++)
		tattrs[i] = (struct v3d_vertex_attr){
			.address = va_vtx + offs[i], .stride = strides[i], .components = comps[i]
		};

	printk(PFX "G2 content textured (tex2d, rpi5_tex's T1 program; texture %ux%u RGBA8 level 0 at "
	       "+0x%x %s, %u bytes, VA 0x%08x, NEAREST, wrap REPEAT; state 0x%08x 0x%08x 0x%08x 0x%08x "
	       "sampler 0x%08x 0x%08x; quad x %u..%u rows %u..%u, texel %ux%u px, texel rows 0..%u "
	       "from the bottom, tol %u)\n",
	       TEX_W, TEX_H, l.slices[0].offset,
	       l.slices[0].tiling == V3D_TEX_TILING_UIF_NO_XOR ? "UIF_NO_XOR" : "not UIF_NO_XOR", l.size,
	       va_tex, rd32le(recs), rd32le(recs + 4), rd32le(recs + 8), rd32le(recs + 12),
	       rd32le(recs + 0x20), rd32le(recs + 0x24), TQ_X0, TQ_X1 - 1u, TQ_Y0, TQ_Y1 - 1u, TQ_PX_X,
	       TQ_PX_Y, TQ_TEX_ROWS - 1u, TEX_TOL);
	return 0;
}

static uint32_t max_chan_diff(uint32_t a, uint32_t b)
{
	uint32_t m = 0;

	for (unsigned int c = 0; c < 4u; c++) {
		uint32_t ca = (a >> (8u * c)) & 0xffu, cb = (b >> (8u * c)) & 0xffu;
		uint32_t d = ca > cb ? ca - cb : cb - ca;

		m = d > m ? d : m;
	}
	return m;
}

/* The fixed points of the pixel lines (verdicts.sh recomputes their bytes):
 * texels (0,0), (5,3), (32,29) at the centre, (63,59), and two clear corners. */
static const struct {
	const char *name;
	uint16_t x, y;
} TEX_POINTS[] = {
	{ "texel 0,0", 487, 805 },    { "texel 5,3", 562, 778 }, { "centre", 960, 540 },
	{ "texel 63,59", 1432, 274 }, { "top-left", 0, 0 },      { "bottom-right", 1919, 1079 },
};

/* The textured frame's read-back lines (the triangle's line shapes); true
 * when every pixel is as tex_want says. */
static bool tex_readback(unsigned int n, const uint8_t *row0, uint32_t clear, uint32_t guard_bad,
			 uint32_t guard_bytes, uint32_t edge_bad)
{
	uint32_t n_in = 0, bad_in = 0, n_out = 0, bad_out = 0, max_in = 0, fwrong = 0;
	uint32_t first_x = 0, first_y = 0;

	for (uint32_t y = 0; y < GLF_H; y++) {
		const uint8_t *row = row0 + (size_t)y * GLF_PITCH;

		for (uint32_t x = 0; x < GLF_W; x++) {
			uint32_t got = rd32le(row + (size_t)x * 4u);
			uint32_t d = max_chan_diff(got, tex_want(x, y, false, clear));
			bool in = x >= TQ_X0 && x < TQ_X1 && y >= TQ_Y0 && y < TQ_Y1;

			if (in) {
				n_in++;
				max_in = d > max_in ? d : max_in;
				fwrong += max_chan_diff(got, tex_want(x, y, true, clear)) > TEX_TOL;
			} else {
				n_out++;
				fwrong += d > TEX_TOL;
			}
			if (d > TEX_TOL) {
				if (bad_in + bad_out == 0) {
					first_x = x;
					first_y = y;
				}
				if (in)
					bad_in++;
				else
					bad_out++;
			}
		}
	}
	uint32_t wrong = bad_in + bad_out;

	printk(PFX "frame %u readback %u px, %u wrong (textured: inside %u/%u wrong, max diff %u, "
	       "outside %u/%u wrong, tol %u), guard %u of %u bytes changed, edge rows %u..%u %u of %u "
	       "bytes changed (record)\n",
	       n, GLF_W * GLF_H, wrong, n_in, bad_in, max_in, n_out, bad_out, TEX_TOL, guard_bad,
	       guard_bytes, GLF_H, GLF_H + edge_rows - 1u, edge_bad, edge_rows * GLF_PITCH);
	for (size_t i = 0; i < NELEM(TEX_POINTS); i++) {
		uint32_t x = TEX_POINTS[i].x, y = TEX_POINTS[i].y;
		const uint8_t *p = row0 + (size_t)y * GLF_PITCH + (size_t)x * 4u;
		uint32_t w = tex_want(x, y, false, clear);

		printk(PFX "frame %u pixel %s (%u,%u): %02x %02x %02x %02x want %02x %02x %02x %02x\n", n,
		       TEX_POINTS[i].name, x, y, p[0], p[1], p[2], p[3], w & 0xffu, (w >> 8) & 0xffu,
		       (w >> 16) & 0xffu, w >> 24);
	}
	if (wrong) {
		const uint8_t *p = row0 + (size_t)first_y * GLF_PITCH + (size_t)first_x * 4u;
		uint32_t w = tex_want(first_x, first_y, false, clear);

		printk(PFX "frame %u first wrong pixel (%u,%u): %02x %02x %02x %02x want 0x%08x\n", n,
		       first_x, first_y, p[0], p[1], p[2], p[3], w);
	}
	/* Orientation: texel row 0 (GL's t = 0, the bottom) must be in the
	 * quad's bottom rows; the flipped compare says whether it is upside down. */
	printk(PFX "frame %u orientation %s (texel row 0 at memory rows %u..%u, the top row is memory "
	       "row 0; %u wrong as rendered, %u wrong flipped)\n",
	       n, wrong == 0 ? "ok" : fwrong == 0 ? "flipped" : "unknown", TQ_Y1 - TQ_PX_Y, TQ_Y1 - 1u,
	       wrong, fwrong);
	return wrong == 0;
}
#endif

int glf_init(void)
{
	struct v3d_clock_ops clk = { .set = clock_set, .ctx = NULL };
	uint32_t hz = 0;
	int rc;

#if RPI5_GL_SCANOUT_TEXTURED
	const char *prog_name = "tex2d (ours, rpi5_tex's)";
	const uint64_t *prog_code[3] = { rpi5_tex_tex2d_fs_code, rpi5_tex_tex2d_vs_code,
					 rpi5_tex_tex2d_cs_code };
	const uint32_t prog_words[3] = { NELEM(rpi5_tex_tex2d_fs_code),
					 NELEM(rpi5_tex_tex2d_vs_code),
					 NELEM(rpi5_tex_tex2d_cs_code) };
#else
	tri_shaders_get(&sh);
	const char *prog_name = sh.name;
	const uint64_t *prog_code[3] = { sh.code[0], sh.code[1], sh.code[2] };
	const uint32_t prog_words[3] = { sh.words[0], sh.words[1], sh.words[2] };
#endif
	printk(PFX "G2 shaders %s (FS %u, VS %u, CS %u instructions), target %ux%u raster RGBA8888 "
	       "pitch %u, buffers %u bytes each (%u guard rows above, %u below)\n",
	       prog_name, prog_words[0], prog_words[1], prog_words[2], GLF_W, GLF_H, GLF_PITCH,
	       FB_BYTES, GUARD_TOP, GUARD_BOT);

	/* M1, rpi5_triangle's */
	rc = rpi_mbox_init();
	printk("M1 mailbox: %d\n", rc);
	if (rc)
		return rc;
	device_map(&r.hub, BCM2712_V3D_HUB_BASE, 0x4000, K_MEM_CACHE_NONE);
	device_map(&r.core, BCM2712_V3D_CORE0_BASE, 0x6000, K_MEM_CACHE_NONE);
	device_map(&r.pm, BCM2712_PM_BASE, 0x1000, K_MEM_CACHE_NONE);
	device_map(&r.sms, BCM2712_V3D_SMS_BASE, 0x700, K_MEM_CACHE_NONE);
	rc = v3d_power_on(&r, &clk);
	printk("M1 power_on: %d, PM_GRAFX 0x%08x\n", rc, sys_read32(r.pm + BCM2712_PM_GRAFX));
	if (rc)
		return rc;
	rc = rpi_clock_rate(RPI_FW_CLK_V3D, &hz);
	printk("M1 V3D clock: rate %d (%u Hz)\n", rc, hz);
	rc = v3d_identify(&r, &id);
	printk("M1 identity: V3D %u.%u, %u core(s), %u QPUs, VPM %u bytes, PA %u / VA %u bits, MMU %s: %d\n",
	       id.ver / 10, id.ver % 10, id.ncores, id.qpu_count, id.vpm_size, id.pa_width,
	       id.va_width, id.has_mmu ? "yes" : "no", rc);
	if (rc)
		return rc;

	/* M2: every buffer mapped once; the two plane buffers last */
	memset(pt, 0, sizeof(pt));
	memset(scratch, 0, sizeof(scratch));
	for (int i = 0; i < 3; i++)
		va_cl[i] = gpu_map(cls[i], CL_BYTES);
	va_code = gpu_map(code, sizeof(code));
	va_vtx = gpu_map(vertex, sizeof(vertex));
	va_ta = gpu_map(tile_alloc, TILE_ALLOC_BYTES);
	va_ts = gpu_map(tile_state, TILE_STATE_BYTES);
	va_ov = gpu_map(overflow, OVERFLOW_BYTES);
	va_fb[0] = gpu_map(fb[0], FB_BYTES);
	va_fb[1] = gpu_map(fb[1], FB_BYTES);
#if RPI5_GL_SCANOUT_TEXTURED
	/* after the two buffers, so that their VAs are the triangle build's */
	va_tex = gpu_map(tex, TEX_BYTES);
	va_recs = gpu_map(recs, PAGE);
	if (!va_tex || !va_recs)
		return -ENOMEM;
#endif
	printk(PFX "G2 page table: PA 0x%llx, %u entries (%u MiB of GPU VA), VA 0x%08x..0x%08x mapped, "
	       "buffer A VA 0x%08x PA 0x%llx, buffer B VA 0x%08x PA 0x%llx\n",
	       (unsigned long long)k_mem_phys_addr(pt), PT_ENTRIES, PT_ENTRIES * PAGE >> 20, VA_FIRST,
	       va_next, va_fb[0], (unsigned long long)k_mem_phys_addr(fb[0]), va_fb[1],
	       (unsigned long long)k_mem_phys_addr(fb[1]));
	if (!va_cl[0] || !va_cl[1] || !va_cl[2] || !va_code || !va_vtx || !va_ta || !va_ts ||
	    !va_ov || !va_fb[0] || !va_fb[1])
		return -ENOMEM;
	if (clean(pt, sizeof(pt), "page table") || clean(scratch, sizeof(scratch), "scratch page"))
		return -EIO;
	v3d_irq_quiesce(&r);
	v3d_caches_init(&r);
	rc = v3d_mmu_init(&r, k_mem_phys_addr(pt), k_mem_phys_addr(scratch));
	printk("M2 mmu_init: %d\n", rc);
	if (rc)
		return rc;

	/* the programs, FS, VS and CS each at its slot of the code page */
	memset(code, 0, sizeof(code));
	for (int s = 0; s < 3; s++) {
		if (prog_words[s] * 8u > CODE_SLOT) {
			printk(PFX "G2 program %d: %u instructions, over its %u-byte slot\n", s,
			       prog_words[s], CODE_SLOT);
			return -E2BIG;
		}
		for (uint32_t i = 0; i < prog_words[s]; i++)
			for (int b = 0; b < 8; b++)
				code[s * CODE_SLOT + i * 8u + b] = (uint8_t)(prog_code[s][i] >> (8 * b));
	}
	memset(vertex, 0, sizeof(vertex));
#if RPI5_GL_SCANOUT_TEXTURED
	tfs = rpi5_tex_tex2d_fs;
	tvs = rpi5_tex_tex2d_vs;
	tcs = rpi5_tex_tex2d_cs;
	tfs.code = va_code;
	tvs.code = va_code + CODE_SLOT;
	tcs.code = va_code + 2u * CODE_SLOT;
	rc = tex_init();
	if (rc)
		return rc;
#else
	printk(PFX "G2 content triangle (rpi5_triangle's clear-then-triangle, %s shaders)\n", sh.name);
	sh.fs.code = va_code;
	sh.vs.code = va_code + CODE_SLOT;
	sh.cs.code = va_code + 2u * CODE_SLOT;
	memcpy(vertex, VERTICES, sizeof(VERTICES));
	for (uint32_t i = 0; i < TRI_SHADER_ATTRS; i++)
		attrs[i] = (struct v3d_vertex_attr){
			.address = va_vtx + (i ? COLOR_OFFSET : 0u),
			.stride = sh.attr_stride[i],
			.components = sh.attr_components[i],
		};
#endif

	/* section 7's sizes, from the driver's own functions */
	v3d_frame_tiling_gen(71, GLF_W, GLF_H, 1, false, V3D_INTERNAL_BPP_32, 4, &tiling);
	v3d_frame_alloc_sizes(&tiling, 1, PAGE, &ta_size, &ts_size);
	edge_rows = tiling.tiles_y * tiling.tile_h - GLF_H;
	printk(PFX "G2 frame %ux%u: tile %ux%u, %ux%u tiles, supertile %ux%u (%ux%u), last tile row "
	       "%u of %u rows (edge rows %u..%u), tile alloc %u (draws 1, array %u), tile state %u "
	       "(array %u)\n",
	       GLF_W, GLF_H, tiling.tile_w, tiling.tile_h, tiling.tiles_x, tiling.tiles_y,
	       tiling.supertile_w, tiling.supertile_h, tiling.frame_w_supertiles,
	       tiling.frame_h_supertiles, tiling.tile_h - edge_rows, tiling.tile_h, GLF_H,
	       GLF_H + edge_rows - 1u, ta_size, TILE_ALLOC_BYTES, ts_size, TILE_STATE_BYTES);
	if (ta_size > TILE_ALLOC_BYTES || ts_size > TILE_STATE_BYTES) {
		printk(PFX "G2 frame sizes: refused, a static array is too small\n");
		return -E2BIG;
	}
	if (edge_rows >= GUARD_BOT) {
		printk(PFX "G2 frame sizes: refused, %u edge rows reach past the %u guard rows\n",
		       edge_rows, GUARD_BOT);
		return -E2BIG;
	}
	ready = true;
	return 0;
}

uint64_t glf_row0_phys(unsigned int b)
{
	return ready && b < 2u ? k_mem_phys_addr(fb[b]) + (uint64_t)GUARD_TOP * GLF_PITCH : 0u;
}

#if !RPI5_GL_SCANOUT_TEXTURED
static void print_pixel(unsigned int n, const char *name, uint32_t x, uint32_t y, const uint8_t *row0)
{
	const uint8_t *p = row0 + (size_t)y * GLF_PITCH + (size_t)x * 4u;

	printk(PFX "frame %u pixel %s (%u,%u): %02x %02x %02x %02x\n", n, name, x, y, p[0], p[1],
	       p[2], p[3]);
}
#endif

/* Bytes of rows [from, to) of buffer b (rows counted from the buffer's
 * start, guard rows included) that no longer hold GUARD_BYTE. */
static uint32_t guard_changed(const uint8_t *buf, uint32_t from, uint32_t to)
{
	uint32_t bad = 0;

	for (uint32_t row = from; row < to; row++)
		bad += tri_check_guard(buf, GLF_PITCH, row, GLF_PITCH, GUARD_BYTE);
	return bad;
}

enum glf_result glf_frame(unsigned int n, unsigned int b)
{
	const char bn = b ? 'B' : 'A';
	uint32_t clear = CLEARS[(n - 1u) % NCLEARS];
	uint8_t *buf = fb[b & 1u];
	uint8_t *row0 = buf + GUARD_TOP * GLF_PITCH;
	struct v3d_stall st;
	struct v3d_cl bcl, rcl, ind;
	struct v3d_triangle_layout lo;
	int rc;

	if (!ready || b > 1u || n == 0u) {
		printk(PFX "frame %u buf %c job error 0x%08x (not set up)\n", n, bn, 0u);
		return GLF_NOT_DONE;
	}

	struct v3d_triangle_frame f = {
		.clear = {
			.width = GLF_W,
			.height = GLF_H,
			.clear_rgba8 = clear,
			.target = va_fb[b] + GUARD_TOP * GLF_PITCH,
			.stride = GLF_PITCH,
			.tile_alloc = va_ta,
		},
		.front_ccw = false, /* both facings drawn: no culling (CFG_BITS) */
#if RPI5_GL_SCANOUT_TEXTURED
		.fs = &tfs,
		.vs = &tvs,
		.cs = &tcs,
		.attrs = tattrs,
		.num_attrs = RPI5_TEX_TEX2D_ATTRS,
		.first_vertex = 0,
		.vertex_count = 6,
#else
		.fs = &sh.fs,
		.vs = &sh.vs,
		.cs = &sh.cs,
		.attrs = attrs,
		.num_attrs = TRI_SHADER_ATTRS,
		.first_vertex = 0,
		.vertex_count = 3,
#endif
	};
	/* glViewport(0, 0, 1920, 1080) with y0_top: GL's top row is memory row 0 */
	v3d_viewport_gl(0, 0, (float)GLF_W, (float)GLF_H, 0, 1, true, GLF_H, &f.vp);
	v3d_wpos_gl(true, GLF_H, &f.wpos);

	v3d_cl_init(&bcl, cls[0], va_cl[0], CL_BYTES);
	v3d_cl_init(&rcl, cls[1], va_cl[1], CL_BYTES);
	v3d_cl_init(&ind, cls[2], va_cl[2], CL_BYTES);
	if (!v3d_frame_build_triangle(&f, &bcl, &rcl, &ind, &lo)) {
		printk(PFX "frame %u buf %c job error 0x%08x (the builder refused the frame: BCL %u, "
		       "RCL %u, indirect %u bytes written)\n",
		       n, bn, 0u, bcl.used, rcl.used, ind.used);
		return GLF_NOT_DONE;
	}
#if !RPI5_GL_SCANOUT_TEXTURED
	{
		const char *first;
		uint32_t bad = tri_shaders_rec_check(&lo.rec, &first);

		if (bad) {
			printk(PFX "frame %u buf %c job error 0x%08x (shader record: %u field(s) differ "
			       "from the %s header, first %s)\n",
			       n, bn, 0u, bad, sh.name, first);
			return GLF_NOT_DONE;
		}
	}
#endif

	/* the buffer pre-filled: guard rows, then the sentinel the clear must
	 * replace; every range the job touches out of the CPU's cache */
	memset(buf, GUARD_BYTE, FB_BYTES);
	memset(row0, SENTINEL_BYTE, (size_t)GLF_H * GLF_PITCH);
	memset(tile_state, 0, sizeof(tile_state));
	memset(overflow, 0, sizeof(overflow));
	if (clean(cls, sizeof(cls), "lists") || clean(code, sizeof(code), "code") ||
	    clean(vertex, sizeof(vertex), "vertices") ||
	    clean(tile_alloc, sizeof(tile_alloc), "tile allocation") ||
	    clean(tile_state, sizeof(tile_state), "tile state") ||
	    clean(overflow, sizeof(overflow), "overflow block") || clean(buf, FB_BYTES, "target")) {
		printk(PFX "frame %u buf %c job error 0x%08x (cache clean)\n", n, bn, 0u);
		return GLF_NOT_DONE;
	}
#if RPI5_GL_SCANOUT_TEXTURED
	if (clean(tex, sizeof(tex), "texture") || clean(recs, sizeof(recs), "records")) {
		printk(PFX "frame %u buf %c job error 0x%08x (cache clean)\n", n, bn, 0u);
		return GLF_NOT_DONE;
	}
	/* the L2T, so that the TMU does not read stale texels (rpi5_tex) */
	v3d_caches_invalidate(&r);
#endif

	uint64_t t0 = k_cycle_get_64();
	uint32_t ov_blocks[1] = { va_ov };
	struct v3d_bin_overflow ov = {
		.blocks = ov_blocks, .nblocks = 1, .block_size = OVERFLOW_BYTES, .used = 0
	};

	v3d_submit_bin(&r, bcl.gpu, bcl.gpu + bcl.used, va_ta, ta_size, va_ts);
	rc = v3d_wait_bin(&r, WAIT_US, &st, &ov);
	if (rc) {
		print_stall(n, "bin", &st);
		if (rc == -ETIMEDOUT)
			printk(PFX "frame %u buf %c job timeout (bin %d)\n", n, bn, rc);
		else
			printk(PFX "frame %u buf %c job error 0x%08x (bin %d%s)\n", n, bn,
			       st.core_int_sts, rc,
			       rc == -ENOMEM ? ", out of memory" : rc == -EFAULT ? ", MMU fault" : "");
		return GLF_NOT_DONE;
	}
	v3d_submit_render(&r, rcl.gpu, rcl.gpu + rcl.used);
	rc = v3d_wait(&r, V3D_CTL_0_INT_STS_INT_FRDONE_SET, WAIT_US, &st);
	if (rc) {
		print_stall(n, "render", &st);
		if (rc == -ETIMEDOUT)
			printk(PFX "frame %u buf %c job timeout (render %d)\n", n, bn, rc);
		else
			printk(PFX "frame %u buf %c job error 0x%08x (render %d%s)\n", n, bn,
			       st.core_int_sts, rc, rc == -EFAULT ? ", MMU fault" : "");
		return GLF_NOT_DONE;
	}
	rc = v3d_caches_clean(&r);
	uint64_t us = k_cyc_to_us_floor64(k_cycle_get_64() - t0);

	if (rc) {
		printk(PFX "frame %u buf %c job error 0x%08x (caches_clean %d)\n", n, bn, 0u, rc);
		return GLF_NOT_DONE;
	}
	printk(PFX "frame %u buf %c job done (bin 0, render 0, caches_clean 0, overflow blocks %u, "
	       "%llu us; BCL %u RCL %u indirect %u bytes, clear 0x%08x, target VA 0x%08x)\n",
	       n, bn, ov.used, (unsigned long long)us, bcl.used, rcl.used, ind.used, clear,
	       f.clear.target);

	/* the read-back: what the GPU wrote, not a line the CPU still holds */
	rc = sys_cache_data_invd_range(buf, FB_BYTES);
	if (rc) {
		printk(PFX "frame %u readback %u px, %u wrong (cache invalidate %d)\n", n,
		       GLF_W * GLF_H, GLF_W * GLF_H, rc);
		return GLF_WRONG;
	}
#if RPI5_GL_SCANOUT_TEXTURED
	{
		uint32_t top_bad = guard_changed(buf, 0, GUARD_TOP);
		uint32_t edge_bad = guard_changed(buf, GUARD_TOP + GLF_H, GUARD_TOP + GLF_H + edge_rows);
		uint32_t bot_bad = guard_changed(buf, GUARD_TOP + GLF_H + edge_rows, FB_ROWS);
		uint32_t guard_bytes = (GUARD_TOP + GUARD_BOT - edge_rows) * GLF_PITCH;
		bool right = tex_readback(n, row0, clear, top_bad + bot_bad, guard_bytes, edge_bad);

		return right && top_bad + bot_bad == 0 ? GLF_OK : GLF_WRONG;
	}
#else
	struct tri_check_in in = {
		.pixels = row0,
		.width = GLF_W,
		.height = GLF_H,
		.stride = GLF_PITCH,
		.tol = TOL,
		.margin = MARGIN,
	};
	for (int v = 0; v < 3; v++) {
		const float *pos = &VERTICES[v * 4];
		const float *col = &VERTICES[(COLOR_OFFSET / 4u) + v * 4];

		in.vx[v] = pos[0] * f.vp.scale[0] + f.vp.translate[0];
		in.vy[v] = pos[1] * f.vp.scale[1] + f.vp.translate[1];
		for (int c = 0; c < 4; c++)
			in.vc[v][c] = unorm8(col[c]);
	}
	for (int c = 0; c < 4; c++)
		in.clear[c] = (uint8_t)(clear >> (8 * c));

	struct tri_check_out o;
	int res = tri_check_run(&in, &o);
	uint32_t wrong = res < 0 ? GLF_W * GLF_H : o.bad_inside + o.bad_outside + o.bad_edge;
	uint32_t top_bad = guard_changed(buf, 0, GUARD_TOP);
	uint32_t edge_bad = guard_changed(buf, GUARD_TOP + GLF_H, GUARD_TOP + GLF_H + edge_rows);
	uint32_t bot_bad = guard_changed(buf, GUARD_TOP + GLF_H + edge_rows, FB_ROWS);
	uint32_t guard_bytes = (GUARD_TOP + GUARD_BOT - edge_rows) * GLF_PITCH;

	printk(PFX "frame %u readback %u px, %u wrong (inside %u/%u wrong, max diff %u, outside %u/%u "
	       "wrong, edge %u/%u wrong, tol %u, rc %d), guard %u of %u bytes changed, edge rows "
	       "%u..%u %u of %u bytes changed (record)\n",
	       n, GLF_W * GLF_H, wrong, o.n_inside, o.bad_inside, o.max_inside_diff, o.n_outside,
	       o.bad_outside, o.n_edge, o.bad_edge, TOL, res, top_bad + bot_bad, guard_bytes, GLF_H,
	       GLF_H + edge_rows - 1u, edge_bad, edge_rows * GLF_PITCH);
	print_pixel(n, "centre", GLF_W / 2u, GLF_H / 2u, row0);
	print_pixel(n, "near apex", (uint32_t)in.vx[2], (uint32_t)in.vy[2] + 20u, row0);
	print_pixel(n, "top-left", 0, 0, row0);
	print_pixel(n, "bottom-right", GLF_W - 1u, GLF_H - 1u, row0);
	print_pixel(n, "last tile row", GLF_W / 2u, GLF_H - 1u, row0);
	if (wrong && res >= 0) {
		const uint8_t *p = row0 + (size_t)o.first_bad_y * GLF_PITCH + o.first_bad_x * 4u;

		printk(PFX "frame %u first wrong pixel (%u,%u): %02x %02x %02x %02x\n", n,
		       o.first_bad_x, o.first_bad_y, p[0], p[1], p[2], p[3]);
	}

	/* Orientation: the apex (GL's top) must be in the top half of memory,
	 * which the HVS shows at the top, and the shape must read back there;
	 * when it does not, the same check with the rows upside down says
	 * whether the picture is flipped. */
	{
		uint32_t apex_row = (uint32_t)in.vy[2];
		const char *ori = "unknown";
		uint32_t fwrong = 0;
		bool flipped_run = false;

		if (wrong == 0 && apex_row < GLF_H / 2u) {
			ori = "ok";
		} else if (res >= 0) {
			struct tri_check_in flip = in;
			struct tri_check_out fo;

			for (int v = 0; v < 3; v++)
				flip.vy[v] = (float)GLF_H - in.vy[v];
			(void)tri_check_run(&flip, &fo);
			fwrong = fo.bad_inside + fo.bad_outside + fo.bad_edge;
			flipped_run = true;
			if (fwrong == 0)
				ori = "flipped";
		}
		if (flipped_run)
			printk(PFX "frame %u orientation %s (apex at memory row %u of %u, the top row "
			       "is memory row 0; %u wrong as rendered, %u wrong flipped)\n",
			       n, ori, apex_row, GLF_H, wrong, fwrong);
		else
			printk(PFX "frame %u orientation %s (apex at memory row %u of %u, the top row "
			       "is memory row 0; %u wrong as rendered, flipped check not run)\n",
			       n, ori, apex_row, GLF_H, wrong);
	}
	return wrong == 0 && top_bad + bot_bad == 0 ? GLF_OK : GLF_WRONG;
#endif
}
