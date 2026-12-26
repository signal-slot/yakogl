/*
 * SPDX-License-Identifier: Apache-2.0 AND MIT
 * SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
 * SPDX-FileCopyrightText: 2022 Imagination Technologies Ltd.
 * SPDX-FileCopyrightText: 2023 Imagination Technologies Ltd.
 * SPDX-FileCopyrightText: 2025 Imagination Technologies Ltd.
 * Which register gets which value, and the transfer fragment program's
 * machine code, follow Mesa 26.2.1 src/imagination/vulkan
 * (pvr_arch_job_transfer.c, pvr_arch_job_common.c, pvr_arch_tex_state.c,
 * pvr_transfer_frag_store.c, pvr_usc.c) (MIT).
 * The upstream part stays under its licence (LICENSES/MIT.txt); our
 * changes are Apache-2.0. See NOTICE.
 */
/*
 * pvr_tq_mip.c -- a glGenerateMipmap chain as TQ_3D blits (pvr_tq_mip.h;
 * issue #1199 candidate 8, path A of docs/notes/pvr-tq-mipmap.md). Built
 * into the driver only with CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP (default n):
 * without it this file is declarations alone.
 *
 * Each level is the blit gl_test's case 252 timed on the AM62P
 * (driver/tools/pvrlab/gl_test_pvr_tq.c, which stays as the probe it is, so
 * that its record can be made again): Mesa's blit of one source without a
 * custom mapping, pvr_3d_copy_blit_core. The hardware background object runs
 * the transfer fragment program over every tile of the destination
 * (CR_ISP_RENDER mode FAST_SCALE), so a job has no host-built ISP input; the
 * program samples the source LINEAR at the pixel's position times the ratio
 * of the two extents, which for a level and the next is the render path's
 * sample (src/pvr/backend.rs, record_mip_level). The command body's layout,
 * and where each word comes from, are that file's header's.
 *
 * What differs from the probe:
 *
 * - a level sits in a physical level wider than its GL extent (the chain's
 *   layout, mip_chain_layout): the source's pitch goes into the image
 *   state's stride and the destination's into the PBE's line stride, the
 *   extents into the image size, the PBE's clip and the tile counts;
 * - several jobs are in flight, so what a body points at is its own: a slot
 *   of the PDS block (the pixel-event program with the destination's PBE
 *   state, the texture-state program) and a slot of the GENERAL block (the
 *   24 shared registers). A slot is written again only once the job that
 *   used it last has completed. The fragment program and the PDS program
 *   that starts it are the same for every job and written once;
 * - nothing is printed.
 */
#include <errno.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "pvr_tq_mip.h"

#ifdef CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP

/* The transfer context is built on the render service's memory context and
 * fenced on its fence word: pvr_render_state(). pvr_render.c defines that
 * only under the three options below (its guard), and this option is not
 * one of them yet, so an image with this option alone would not link. Say so
 * here instead; this block goes when that guard names this option. */
#if !defined(CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF) && !defined(CONFIG_GL_TEST_PVR_TQ) && \
	!defined(CONFIG_GL_TEST_PVR_HWR)
#error "CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP needs CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y for now: pvr_render.c builds pvr_render_state() only with it"
#endif

#define PVR_MESA_NO_PDS
#include "pvr_mesa.h"

/* driver/src/pvr_types.h (struct pvr_gpu_bo, for pvr_render.h) and Mesa's
 * src/imagination/include/pvr_types.h, which pvr_mesa.h has just included,
 * have the same include guard and nothing else in common. */
#undef PVR_TYPES_H
#include "pvr_pds_pixel_event_gen.h"
#include "pvr_pds_render_gen.h"
#include "pvr_render.h"
#include "pvr_render_regs.h"

#include "yakogl_drivers.h"

/* driver/src/pvr_drv.h, which is Zephyr's to include. */
struct yd_pvr_km *pvr_km(void);
const struct yd_pvr_render *pvr_render_state(void);

/* The body's dwords: the DDK 25.2 firmware's RGXFWIF_CMDTRANSFER as
 * gl_test_pvr_tq.c gives it (160 bytes; the record of its board run is the
 * slice tools/cts/log/2026-12-24-am62p-gltest-fa3e101e-tqbody). */
enum {
	TQ_DW_FRAME_NUM = 0,          /* cmn.frame_num, then padding */
	TQ_DW_ISP_BGOBJVALS = 2,
	TQ_DW_USC_PIXEL_OUTPUT_CTRL = 3,
	TQ_DW_USC_CLEAR_REGISTER0 = 4, /* ..3 */
	TQ_DW_ISP_MTILE_SIZE = 8,
	TQ_DW_ISP_RENDER_ORIGIN = 9,
	TQ_DW_ISP_CTL = 10,
	TQ_DW_ISP_AA = 11,
	TQ_DW_EVENT_PIXEL_PDS_INFO = 12,
	TQ_DW_EVENT_PIXEL_PDS_CODE = 13,
	TQ_DW_EVENT_PIXEL_PDS_DATA = 14,
	TQ_DW_ISP_RENDER = 15,
	TQ_DW_ISP_RGN = 16,
	TQ_DW_FRAG_SCREEN = 17,
	TQ_DW_PDS_BGND0_BASE = 18,    /* 64 bits each from here */
	TQ_DW_PDS_BGND1_BASE = 20,
	TQ_DW_PDS_BGND3_SIZEINFO = 22,
	TQ_DW_ISP_MTILE_BASE = 24,
	TQ_DW_PBE_WORD0_MRT0 = 26,    /* target t: word 0 at 26 + 4t, word 1 at 28 + 4t */
	TQ_DW_FLAGS = 38,
	TQ_DW_COUNT = 40,             /* flags, then padding */
};
#define TQ_BODY_BYTES (TQ_DW_COUNT * 4u)

/* Mesa's pvr_uscgen_tq (pvr_usc.c) as Mesa 26.2.1's pco compiles it for the
 * BXS-4-64 (BVNC 36.53.104.796) with the properties pvr_3d_copy_blit_core
 * gives it for this blit; the words, their capture and what the program
 * reads are gl_test_pvr_tq.c's (tq_usc[] there, word for word):
 *   sh0..3    the image state words,
 *   sh8..11   the sampler state words,
 *   sh20..23  x scale, x offset, y scale, y offset: the texel sampled is
 *             (x * sh20 + sh21, y * sh22 + sh23), non-normalised,
 * 5 temporaries, one output dword in pixel output 0. */
#define TQ_USC_TEMPS 5u
#define TQ_SH_IMAGE 0u
#define TQ_SH_SAMPLER 8u
#define TQ_SH_FLOATS 20u
#define TQ_SH_COUNT 24u
static const uint32_t tq_usc[] = {
	0x9c009257, 0xa0408010, 0x2c003000, 0xd255ff40, 0x80020140, 0x408180a0, 0xd300c299, 0x9ca0f03c,
	0xcfc0871e, 0x20001180, 0x9256ff40, 0x803fd300, 0x001083c1, 0x92564130, 0x803fd300, 0x001083c2,
	0xd2784230, 0xf23cd000, 0xc18787b0, 0x421080e0, 0x92574011, 0x80109c00, 0x3000a040, 0xff412c00,
	0x0140d255, 0x80a18002, 0xc2994181, 0xf03cd300, 0x871e9ca0, 0x1180cfc1, 0xff412000, 0xd3009256,
	0x83c4803f, 0x42300010, 0xd3009256, 0x83c5803f, 0x43300010, 0xd000d278, 0x87b0f23c, 0x80e1c287,
	0x41114310, 0x87008235, 0x00000896, 0x82364200, 0x62c1c000, 0x00801780, 0x82354300, 0x08948700,
	0x41000000, 0xc0008236, 0x158061c0, 0x42000080, 0xf400a067, 0x6280085c, 0x80880880, 0x800200a0,
	0x9257ff6a, 0x80209c06, 0x1040a040, 0xff442c00, 0x87808a34, 0x20000044,
};

/* This core's tiles (bxs-4-64.h tile_size_x, tile_size_y). */
#define TQ_TILE 16u
/* The largest level a job reads, and writes: a 4096-texel level 0 and its
 * level 1 (the fields of CR_ISP_MTILE_SIZE and CR_FRAG_SCREEN hold both). */
#define TQ_SRC_MAX 4096u
#define TQ_DST_MAX 2048u

/* The slots: more than two of the longest chains (12 blits), so that a chain
 * seldom waits for the one before it. In the PDS block the first slot's
 * worth holds the program every job shares (the fragment program's kick:
 * data, the code behind it); each program starts on a 64-byte line, since
 * the registers that name them take 16-byte aligned offsets. */
#define TQ_SLOTS 32u
#define TQ_PDS_SLOT_BYTES 0x100u
#define TQ_PDS_KICK 0x000u         /* of the block */
#define TQ_PDS_EVENT_DATA 0x000u   /* of a slot: the pixel-event program, data then code */
#define TQ_PDS_EVENT_CODE 0x040u
#define TQ_PDS_TEX_DATA 0x080u     /* the texture-state program, data then code */
#define TQ_PDS_TEX_CODE 0x0c0u
#define TQ_PDS_BYTES ((TQ_SLOTS + 1u) * TQ_PDS_SLOT_BYTES)
#define TQ_GEN_SLOT_BYTES 128u     /* the 24 shared registers */
#define TQ_GEN_BYTES (TQ_SLOTS * TQ_GEN_SLOT_BYTES)
#define TQ_USC_BYTES 4096u
_Static_assert(TQ_SH_COUNT * 4u <= TQ_GEN_SLOT_BYTES, "a slot holds the shared registers");
_Static_assert(sizeof(tq_usc) <= TQ_USC_BYTES, "the block holds the fragment program");
_Static_assert(TQ_SLOTS >= 2u * YD_PVR_TQ_CHAIN_MAX_JOBS, "two chains' slots");
_Static_assert(PVR_TQ_MIP_MAX_LEVELS - 1u == YD_PVR_TQ_CHAIN_MAX_JOBS, "a chain's blits");
_Static_assert(TQ_BODY_BYTES <= PVR_DEBUG_TQ_CMD_MAX_BYTES, "RGXFWIF_CMDTRANSFER fits a command");

/* How long a chain waits for the blits before it: for their slots, and for
 * room in the transfer context's command buffer. */
#define TQ_BUSY_WAIT_US 100000u

static struct pvr_debug_tq tq;
static struct pvr_gpu_bo tq_pds, tq_usc_bo, tq_gen;
static bool tq_blocks;
/* The sizes pvr_setup_hwbg_object takes of the texture-state program, the
 * same for every slot (one DMA of 24 registers). */
static uint32_t tq_tex_data_dw, tq_tex_temps;
/* The transfer fence of the job that used each slot last (0: none yet), and
 * the slot the next job takes. */
static uint32_t tq_slot_fence[TQ_SLOTS];
static uint32_t tq_slot_next;
static uint32_t tq_bodies[YD_PVR_TQ_CHAIN_MAX_JOBS][TQ_DW_COUNT];

static void put64(uint32_t *cmd, unsigned dw, uint64_t v)
{
	cmd[dw] = (uint32_t)v;
	cmd[dw + 1] = (uint32_t)(v >> 32);
}

static uint32_t float_bits(float f)
{
	uint32_t u;

	memcpy(&u, &f, sizeof(u));
	return u;
}

/* Clean `n` bytes at `p` to memory (the kernel side's cache hook). */
static void tq_clean(const void *p, size_t n)
{
	const struct yd_pvr_km *k = pvr_km();

	k->ops->flush(k->ops->ctx, p, n);
}

/* Wrap-safe "the fence word has reached `want`". */
static bool tq_reached(uint32_t have, uint32_t want)
{
	return (int32_t)(have - want) >= 0;
}

/* The blocks, the fragment program and the PDS program that starts it
 * (Mesa pvr_transfer_frag_store_entry_data_create), the first time. */
static int tq_setup(void)
{
	struct pvr_pds_render_kick_usc_info kick_info;
	uint32_t kick_data[8], kick_code[2];

	if (tq_blocks)
		return 0;
	if (tq_pds.cpu == NULL && pvr_render_alloc(PVR_RENDER_HEAP_PDS, TQ_PDS_BYTES, &tq_pds) != 0)
		return -ENOMEM;
	if (tq_usc_bo.cpu == NULL && pvr_render_alloc(PVR_RENDER_HEAP_USC, TQ_USC_BYTES, &tq_usc_bo) != 0)
		return -ENOMEM;
	if (tq_gen.cpu == NULL && pvr_render_alloc(PVR_RENDER_HEAP_GENERAL, TQ_GEN_BYTES, &tq_gen) != 0)
		return -ENOMEM;

	memcpy(tq_usc_bo.cpu, tq_usc, sizeof(tq_usc));
	tq_clean(tq_usc_bo.cpu, TQ_USC_BYTES);

	memset(kick_data, 0, sizeof(kick_data));
	memset(kick_code, 0, sizeof(kick_code));
	if (pvr_pds_render_kick_usc_program(tq_usc_bo.heap_off, TQ_USC_TEMPS, PVR_PDS_RENDER_SAMPLE_RATE_INSTANCE,
					    kick_data, kick_code, &kick_info) != 0 ||
	    kick_info.data_size_dw > 8u || kick_info.code_size_dw > 2u ||
	    (kick_info.data_size_dw + kick_info.code_size_dw) * 4u > TQ_PDS_SLOT_BYTES)
		return -EINVAL;
	memset(tq_pds.cpu, 0, TQ_PDS_BYTES);
	memcpy(tq_pds.cpu + TQ_PDS_KICK, kick_data, kick_info.data_size_dw * 4u);
	memcpy(tq_pds.cpu + TQ_PDS_KICK + kick_info.data_size_dw * 4u, kick_code, kick_info.code_size_dw * 4u);
	tq_clean(tq_pds.cpu, TQ_PDS_BYTES);
	memset(tq_gen.cpu, 0, TQ_GEN_BYTES);
	tq_clean(tq_gen.cpu, TQ_GEN_BYTES);
	tq_blocks = true;
	return 0;
}

/* The end of tile of one job in `slot`: the PBE state words of the
 * destination into the slot's pixel-event program, and the registers that
 * name it (Mesa pvr_pbe_setup, pvr_pbe_setup_emit). */
static bool tq_end_of_tile(uint32_t slot, uint64_t dst_gpu, const struct pvr_tq_mip_level *dst,
			   const struct pvr_render_static *st, uint32_t *cmd)
{
	const uint32_t at = (slot + 1u) * TQ_PDS_SLOT_BYTES;
	uint32_t emit[2], data[8], code[4], dsz = 0, csz = 0, w;
	uint64_t pbe[2];

	/* pvr_arch_pbe_pack_state for VK_FORMAT_R8G8B8A8_UNORM out of the
	 * F16_U8 program (pvr_pbe_setup_swizzle: 8 bits a channel). */
	pvr_pack(&emit[0], PBESTATE_STATE_WORD0, s) {
		s.address_low = PVR_DEV_ADDR(dst_gpu);
	}
	pvr_pack(&emit[1], PBESTATE_STATE_WORD1, s) {
		s.address_high = PVR_DEV_ADDR(dst_gpu);
		s.source_format = ROGUE_PBESTATE_SOURCE_FORMAT_8_PER_CHANNEL;
		s.source_pos = ROGUE_PBESTATE_SOURCE_POS_START_BIT0;
		s.mrt_index = 0;
		s.norm = true;
		s.packmode = ROGUE_PBESTATE_PACKMODE_U8U8U8U8;
	}
	memset(data, 0, sizeof(data));
	memset(code, 0, sizeof(code));
	/* the end-of-tile USC program of one emit, the transfer context's */
	if (pvr_pds_generate_pixel_event_tq(st->eot_doutu_src0_n[1], emit, 1, 0, data, code, &dsz, &csz) != 0 ||
	    dsz * 4u > TQ_PDS_EVENT_CODE - TQ_PDS_EVENT_DATA || csz * 4u > TQ_PDS_TEX_DATA - TQ_PDS_EVENT_CODE)
		return false;
	memcpy(tq_pds.cpu + at + TQ_PDS_EVENT_DATA, data, dsz * 4u);
	memcpy(tq_pds.cpu + at + TQ_PDS_EVENT_CODE, code, csz * 4u);

	cmd[TQ_DW_EVENT_PIXEL_PDS_INFO] = pvr_cr_event_pixel_pds_info(1);
	pvr_pack(&w, CR_EVENT_PIXEL_PDS_DATA, r) {
		r.addr = PVR_DEV_ADDR(tq_pds.heap_off + at + TQ_PDS_EVENT_DATA);
	}
	cmd[TQ_DW_EVENT_PIXEL_PDS_DATA] = w;
	pvr_pack(&w, CR_EVENT_PIXEL_PDS_CODE, r) {
		r.addr = PVR_DEV_ADDR(tq_pds.heap_off + at + TQ_PDS_EVENT_CODE);
	}
	cmd[TQ_DW_EVENT_PIXEL_PDS_CODE] = w;

	/* the destination's PBE register words: linear, clipped to the
	 * level's extent, rows `pitch` texels apart, identity swizzle
	 * (pvr_get_format_swizzle of R8G8B8A8_UNORM) */
	pvr_pbe_reg_words_linear_rgba(dst->w, dst->h, dst->pitch, pbe);
	put64(cmd, TQ_DW_PBE_WORD0_MRT0, pbe[0]);
	put64(cmd, TQ_DW_PBE_WORD0_MRT0 + 2, pbe[1]);
	return true;
}

/* The shared registers of one job in `slot` and the program that loads
 * them; the background object's registers (Mesa pvr_3d_copy_blit_core's
 * source branch, pvr_setup_hwbg_object). */
static bool tq_background(uint32_t slot, uint64_t src_gpu, const struct pvr_tq_mip_level *src,
			  const struct pvr_tq_mip_level *dst, uint32_t *cmd)
{
	const uint32_t at = (slot + 1u) * TQ_PDS_SLOT_BYTES;
	const struct pvr_pds_dma_kick dma = {
		.address = tq_gen.gpu + slot * TQ_GEN_SLOT_BYTES,
		.dwords = TQ_SH_COUNT,
		.dest_offset = 0,
	};
	struct pvr_pds_render_color_upload_info tex_info;
	uint32_t tex_data[4], tex_code[4];
	uint32_t *sh = (uint32_t *)(void *)(tq_gen.cpu + slot * TQ_GEN_SLOT_BYTES);
	uint64_t bgnd[3];

	/* the shared registers: image and sampler state, then the constants */
	memset(sh, 0, TQ_SH_COUNT * 4u);
	/* pvr_arch_pack_tex_state: VK_FORMAT_R8G8B8A8_UNORM, linear, 2D, one
	 * level, the stride in texels (the physical level's row) */
	pvr_pack(&sh[TQ_SH_IMAGE], TEXSTATE_IMAGE_WORD0, w0) {
		w0.textype = ROGUE_TEXSTATE_TEXTYPE_STRIDE;
		w0.texformat = ROGUE_TEXSTATE_FORMAT_U8U8U8U8;
		w0.smpcnt = 0;
		w0.swiz0 = ROGUE_TEXSTATE_SWIZ_SRCCHAN_0;
		w0.swiz1 = ROGUE_TEXSTATE_SWIZ_SRCCHAN_1;
		w0.swiz2 = ROGUE_TEXSTATE_SWIZ_SRCCHAN_2;
		w0.swiz3 = ROGUE_TEXSTATE_SWIZ_SRCCHAN_3;
		w0.width = src->w - 1u;
		w0.height = src->h - 1u;
	}
	pvr_pack(&sh[TQ_SH_IMAGE + 2u], TEXSTATE_STRIDE_IMAGE_WORD1, w1) {
		w1.stride = src->pitch - 1u;
		w1.num_mip_levels = 1;
		w1.mipmaps_present = false;
		w1.texaddr = PVR_DEV_ADDR(src_gpu);
		w1.alpha_msb = true; /* vk_format_is_alpha_on_msb */
	}
	/* pvr_sampler_state_for_surface, PVR_FILTER_LINEAR, nn_coords (the
	 * program is not iterated); the sampler's second word stays 0 */
	pvr_pack(&sh[TQ_SH_SAMPLER], TEXSTATE_SAMPLER_WORD0, s) {
		s.anisoctl = ROGUE_TEXSTATE_ANISOCTL_DISABLED;
		s.minlod = ROGUE_TEXSTATE_CLAMP_MIN;
		s.maxlod = ROGUE_TEXSTATE_CLAMP_MIN;
		s.dadjust = ROGUE_TEXSTATE_DADJUST_MIN_UINT;
		s.minfilter = ROGUE_TEXSTATE_FILTER_LINEAR;
		s.magfilter = ROGUE_TEXSTATE_FILTER_LINEAR;
		s.non_normalized_coords = true;
		s.addrmode_u = ROGUE_TEXSTATE_ADDRMODE_CLAMP_TO_EDGE;
		s.addrmode_v = ROGUE_TEXSTATE_ADDRMODE_CLAMP_TO_EDGE;
	}
	/* pvr_dma_texture_floats, PVR_INT_COORD_SET_FLOATS_4, both rectangles
	 * at the origin: source extent over destination extent, offset 0 */
	sh[TQ_SH_FLOATS + 0u] = float_bits((float)src->w / (float)dst->w);
	sh[TQ_SH_FLOATS + 1u] = float_bits(0.0f);
	sh[TQ_SH_FLOATS + 2u] = float_bits((float)src->h / (float)dst->h);
	sh[TQ_SH_FLOATS + 3u] = float_bits(0.0f);
	tq_clean(sh, TQ_GEN_SLOT_BYTES);

	/* pvr_pds_unitex: one texture DMA of all 24, no uniform program */
	memset(tex_data, 0, sizeof(tex_data));
	memset(tex_code, 0, sizeof(tex_code));
	if (pvr_pds_render_dma_program(&dma, 1, 0, tex_data, tex_code, &tex_info) != 0 || tex_info.data_size_dw > 4u ||
	    tex_info.code_size_dw > 4u)
		return false;
	memcpy(tq_pds.cpu + at + TQ_PDS_TEX_DATA, tex_data, tex_info.data_size_dw * 4u);
	memcpy(tq_pds.cpu + at + TQ_PDS_TEX_CODE, tex_code, tex_info.code_size_dw * 4u);
	tq_tex_data_dw = tex_info.data_size_dw;
	tq_tex_temps = tex_info.temps_used;

	/* pvr_setup_hwbg_object: the shared registers in units of 16, the
	 * texture-state data rounded up to and counted in units of 4 dwords,
	 * the PDS temporaries in units of 4 */
	pvr_cr_pds_bgnd(tq_pds.heap_off + TQ_PDS_KICK, tq_pds.heap_off + at + TQ_PDS_TEX_CODE,
			tq_pds.heap_off + at + TQ_PDS_TEX_DATA, (TQ_SH_COUNT + 15u) / 16u, (tq_tex_data_dw + 3u) / 4u,
			(tq_tex_temps + 3u) / 4u, bgnd);
	put64(cmd, TQ_DW_PDS_BGND0_BASE, bgnd[0]);
	put64(cmd, TQ_DW_PDS_BGND1_BASE, bgnd[1]);
	put64(cmd, TQ_DW_PDS_BGND3_SIZEINFO, bgnd[2]);
	cmd[TQ_DW_ISP_BGOBJVALS] = pvr_cr_isp_bgobjvals(true, false, 0);
	return true;
}

/* The body of the blit of `src` to `dst`, both of the chain at `base`, with
 * its programs in `slot`. */
static bool tq_body(uint32_t slot, uint64_t base, const struct pvr_tq_mip_level *src,
		    const struct pvr_tq_mip_level *dst, const struct pvr_render_static *st, uint32_t *cmd)
{
	uint32_t w;

	memset(cmd, 0, TQ_BODY_BYTES);
	memset(tq_pds.cpu + (slot + 1u) * TQ_PDS_SLOT_BYTES, 0, TQ_PDS_SLOT_BYTES);
	if (!tq_end_of_tile(slot, base + dst->off, dst, st, cmd) || !tq_background(slot, base + src->off, src, dst, cmd))
		return false;
	tq_clean(tq_pds.cpu + (slot + 1u) * TQ_PDS_SLOT_BYTES, TQ_PDS_SLOT_BYTES);

	/* pvr_isp_tiles: the destination in tiles from the origin, no tile
	 * pairing (pvr_pbe_setup leaves PVR_PAIRED_TILES_NONE) */
	pvr_pack(&w, CR_ISP_MTILE_SIZE, r) {
		r.x = (dst->w + TQ_TILE - 1u) / TQ_TILE;
		r.y = (dst->h + TQ_TILE - 1u) / TQ_TILE;
	}
	cmd[TQ_DW_ISP_MTILE_SIZE] = w;
	pvr_pack(&w, CR_ISP_RENDER_ORIGIN, r) {
		r.x = 0;
		r.y = 0;
	}
	cmd[TQ_DW_ISP_RENDER_ORIGIN] = w;
	/* pvr_arch_setup_tiles_in_flight for one output dword a pixel on this
	 * core: the width rounds up to usc_min_output_registers_per_pix (2),
	 * all 16 partitions, six ISP tiles in flight (pipe_enable 5); and
	 * pvr_isp_tiles' process_empty_tiles */
	cmd[TQ_DW_USC_PIXEL_OUTPUT_CTRL] = pvr_cr_usc_pixel_output_ctrl(2, 16);
	cmd[TQ_DW_ISP_CTL] = pvr_cr_isp_ctl(false, true, false, 5);
	cmd[TQ_DW_ISP_AA] = pvr_cr_isp_aa(1);
	/* pvr_3d_copy_blit_core: FAST_SCALE, and pvr_isp_scan_direction for a
	 * source that is not the destination */
	pvr_pack(&w, CR_ISP_RENDER, r) {
		r.mode_type = ROGUE_CR_ISP_RENDER_MODE_TYPE_FAST_SCALE;
		r.dir_type = ROGUE_CR_DIR_TYPE_TL2BR;
	}
	cmd[TQ_DW_ISP_RENDER] = w;
	/* gpu_multicore_support */
	pvr_pack(&w, CR_FRAG_SCREEN, r) {
		r.xmax = dst->w - 1u;
		r.ymax = dst->h - 1u;
	}
	cmd[TQ_DW_FRAG_SCREEN] = w;
	return true;
}

/* A level this path reads or writes: its extent inside its physical level. */
static bool tq_level_ok(const struct pvr_tq_mip_level *l, uint32_t max)
{
	return l->w != 0 && l->h != 0 && l->w <= max && l->h <= max && l->pitch >= l->w && l->pitch <= TQ_SRC_MAX &&
	       l->rows >= l->h;
}

int pvr_tq_mip_chain(struct pvr_tq_mip_chain *c)
{
	struct yd_pvr_km *km = pvr_km();
	const struct yd_pvr_render *r = pvr_render_state();
	struct pvr_render_static st;
	uint32_t n, l, fence = 0;
	int rc;

	if (c == NULL || c->levels < 2u || c->levels > PVR_TQ_MIP_MAX_LEVELS || !tq_level_ok(&c->lv[0], TQ_SRC_MAX))
		return -EINVAL;
	n = c->levels - 1u;
	for (l = 1; l <= n; l++) {
		/* the PBE writes rows in pixel pairs: a level one texel a row
		 * with rows under it cannot be a target */
		if (!tq_level_ok(&c->lv[l], TQ_DST_MAX) || ((c->lv[l].pitch & 1u) != 0u && c->lv[l].rows > 1u))
			return -EINVAL;
	}
	if (pvr_render_static_get(&st) != 0)
		return -EINVAL;
	rc = tq_setup();
	if (rc != 0)
		return rc;
	if (tq.live == 0u) {
		rc = yd_pvr_tq_create(km, r, &tq);
		if (rc != 0)
			return rc;
	}
	/* the slots the chain takes are free once their last jobs are done */
	for (l = 0; l < n; l++) {
		const uint32_t last = tq_slot_fence[(tq_slot_next + l) % TQ_SLOTS];

		if (!tq_reached(yd_pvr_tq_completed(km, &tq), last) && yd_pvr_tq_wait(km, &tq, last, TQ_BUSY_WAIT_US) != 0)
			return -EBUSY;
	}
	for (l = 1; l <= n; l++) {
		if (!tq_body((tq_slot_next + l - 1u) % TQ_SLOTS, c->base_gpu, &c->lv[l - 1u], &c->lv[l], &st,
			     tq_bodies[l - 1u]))
			return -EINVAL;
	}
	rc = yd_pvr_tq_submit_chain(km, r, &tq, &tq_bodies[0][0], TQ_BODY_BYTES, n, c->after, &fence);
	if (rc == -EBUSY) {
		/* the command buffer is full of jobs the firmware has not read:
		 * once the last of them is done it has */
		if (yd_pvr_tq_wait(km, &tq, tq.seq, TQ_BUSY_WAIT_US) != 0)
			return -EBUSY;
		rc = yd_pvr_tq_submit_chain(km, r, &tq, &tq_bodies[0][0], TQ_BODY_BYTES, n, c->after, &fence);
	}
	if (rc != 0)
		return rc;
	/* job l of the chain has fence `fence` - n + l */
	for (l = 1; l <= n; l++)
		tq_slot_fence[(tq_slot_next + l - 1u) % TQ_SLOTS] = fence - n + l;
	tq_slot_next = (tq_slot_next + n) % TQ_SLOTS;
	c->fence = fence;
	return 0;
}

int pvr_tq_mip_wait(struct pvr_tq_mip_wait *w)
{
	struct yd_pvr_km *km = pvr_km();

	if (w == NULL || tq.live == 0u)
		return -EINVAL;
	if (w->timeout_us == 0u) {
		w->completed = yd_pvr_tq_completed(km, &tq);
		return tq_reached(w->completed, w->fence) ? 0 : -EAGAIN;
	}
	{
		const int rc = yd_pvr_tq_wait(km, &tq, w->fence, w->timeout_us);

		w->completed = yd_pvr_tq_completed(km, &tq);
		return rc;
	}
}

#endif /* CONFIG_YAKOGL_DRV_GPU_PVR_TQ_MIPMAP */
