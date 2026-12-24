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
 * gl_test_pvr_tq.c -- the TQ_3D command body of gl_test's case 252 (tqprobe,
 * gl_test.c): one RGBA8 2D blit of a mip level to the next (256x256 to
 * 128x128, a 2x box-downsample), for the candidate-8 timing of issue #1199
 * (docs/notes/pvr-tq-mipmap.md, "Case 252"). An experiment: built only with
 * CONFIG_GL_TEST_PVR_TQ (driver/samples/zephyr/gl_test/CMakeLists.txt), and
 * nothing in a product path calls it.
 *
 * It is Mesa's blit of one source without a custom mapping,
 * pvr_3d_copy_blit_core (pvr_arch_job_transfer.c): the hardware background
 * object runs the transfer fragment program over every tile of the
 * destination (CR_ISP_RENDER mode FAST_SCALE), so the job has no host-built
 * ISP input. b->isp_cpu stays unused, and isp_mtile_base and isp_rgn, which
 * Mesa writes only for a clip blit (pvr_isp_ctrl_stream, FAST_2D), stay 0.
 *
 * What the body points at, and where each part comes from:
 *
 * - the end of tile: Mesa's pvr_pbe_setup / pvr_pbe_setup_emit. The PBE
 *   state words of the destination (pvr_arch_pbe_pack_state: linear,
 *   U8U8U8U8, 8 bits a channel from one packed output dword), the
 *   pixel-event PDS program that hands them to the end-of-tile USC program
 *   (pvr_pds_generate_pixel_event_tq, driver/src), and that USC program,
 *   which the render service already holds for one target (pvr_usc_eot with
 *   the transfer context's properties; pvr_render_static_get);
 * - the fragment program: Mesa's pvr_uscgen_tq (pvr_usc.c) for
 *   PVR_TRANSFER_PBE_PIXEL_SRC_F16_U8, the words tq_usc[] below, and the PDS
 *   program that starts it (pvr_transfer_frag_store_entry_data_create;
 *   pvr_pds_render_kick_usc_program, driver/src);
 * - its shared registers: the source's image state (pvr_arch_pack_tex_state,
 *   a linear "STRIDE" 2D texture), the sampler (pvr_sampler_state_for_surface:
 *   LINEAR, clamp to edge, non-normalised coordinates) and the four
 *   coordinate constants (pvr_dma_texture_floats), copied in by one DMA of
 *   the texture-state PDS program (pvr_pds_unitex;
 *   pvr_pds_render_dma_program, driver/src);
 * - the registers: pvr_3d_copy_blit_core, pvr_setup_hwbg_object,
 *   pvr_isp_tiles and pvr_arch_setup_tiles_in_flight.
 *
 * The order of the body's words is not Mesa's to give: Mesa's
 * rogue_fwif_cmd_transfer (winsys/pvrsrvkm/fw-api/pvr_rogue_fwif.h) is the
 * DDK 1.17 firmware's. The order used here is that one with this core's
 * features applied (no isp_xtp_pipe_enable, frag_screen present, two PBE
 * register words a target), 160 bytes, as the tq3d-body-study item of plan
 * #518 found it for the DDK 25.2 firmware (issue #1199). No board has run
 * it yet, so every word written is also printed ("tq-body: ..." lines), and
 * case 252 checks the destination's pixels after the first job.
 *
 * CONFIG_GL_TEST_PVR_TQ_FILL is Mesa's fill instead
 * (PVR_TRANSFER_CMD_FLAGS_FILL): no background object and no fragment
 * program, the clear registers hold one colour. It tells a fault of the
 * body, the PBE words or the end of tile from a fault of the shader side.
 */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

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

#include "gl_test_pvr_tq.h"

/* The body's dwords (the order: see the file's header). */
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
_Static_assert(TQ_DW_COUNT * 4 == GL_TEST_TQ_BODY_BYTES, "RGXFWIF_CMDTRANSFER is 160 bytes");

#ifndef CONFIG_GL_TEST_PVR_TQ_FILL
/* Mesa's pvr_uscgen_tq (pvr_usc.c) as Mesa 26.2.1's pco compiles it for the
 * BXS-4-64 (BVNC 36.53.104.796), with the properties pvr_3d_copy_blit_core
 * gives it for this blit:
 *   iterated false, full_rate false, pick_component false; layer: msaa
 *   false, sample_count 1, resolve_op PVR_RESOLVE_BLEND, pbe_format
 *   PVR_TRANSFER_PBE_PIXEL_SRC_F16_U8, sample false, layer_floats
 *   PVR_INT_COORD_SET_FLOATS_4, byte_unwind 0, linear false
 * and the shared-register layout of pvr_transfer_frag_store_entry_data_compile
 * (one combined image sampler descriptor from register 0). The compiler's
 * answers: 5 temporaries, entry at 0, no coefficients (the coordinate is the
 * pixel's own position), one output dword in pixel output 0, and it reads
 *   sh0..3    the image state words,
 *   sh8..11   the sampler state words,
 *   sh20..23  x scale, x offset, y scale, y offset: the texel sampled is
 *             (x * sh20 + sh21, y * sh22 + sh23), non-normalised,
 * 24 shared registers in all, none of the compiler's own. It samples four
 * normalised floats and packs them to 8 bits each (pck.scale.u8888).
 * Captured 2026-12-24 with the PCO_SHC dependency's Mesa build (LLVM/clang
 * 21.1.8, the tree tools/pco_shc/build_pco_shc.sh makes), by a program that
 * calls pvr_uscgen_tq as tools/pco_shc/capture_spm_load.c calls
 * pvr_uscgen_spm_load and prints pco_shader_binary_data. tools/pco_shc has
 * no row that regenerates these words. */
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
#define TQ_USC_DWORDS (sizeof(tq_usc) / sizeof(tq_usc[0]))
#endif /* !CONFIG_GL_TEST_PVR_TQ_FILL */

/* This core's tiles (bxs-4-64.h tile_size_x, tile_size_y). */
#define TQ_TILE 16u

/* The blocks the body points at, one page per heap, taken from the render
 * pool the first time and kept (the pool is the render service's; a case
 * run does not give memory back). In the PDS page each program starts on a
 * 64-byte line: the registers that name them take 16-byte aligned offsets. */
#define TQ_BLOCK_BYTES 4096u
#define TQ_PDS_EVENT_DATA 0x000u   /* the pixel-event program: data, then code */
#define TQ_PDS_EVENT_CODE 0x040u
#define TQ_PDS_KICK 0x080u         /* the fragment program's kick: data, code behind it */
#define TQ_PDS_TEX_DATA 0x0c0u     /* the texture-state program: data, then code */
#define TQ_PDS_TEX_CODE 0x100u

static struct pvr_gpu_bo tq_pds, tq_usc_bo, tq_gen;
static bool tq_blocks;

static void put64(uint32_t *cmd, unsigned dw, uint64_t v)
{
	cmd[dw] = (uint32_t)v;
	cmd[dw + 1] = (uint32_t)(v >> 32);
}

/* The end of tile: the PBE state words of the destination into the
 * pixel-event program, and the registers that name it (Mesa pvr_pbe_setup,
 * pvr_pbe_setup_emit). */
static bool tq_end_of_tile(const struct gl_test_tq_blit *b, const struct pvr_render_static *st, uint32_t *cmd)
{
	uint32_t emit[2], data[8], code[4], dsz = 0, csz = 0, w;
	uint64_t pbe[2];

	/* pvr_arch_pbe_pack_state for VK_FORMAT_R8G8B8A8_UNORM out of the
	 * F16_U8 program (pvr_pbe_setup_swizzle: 8 bits a channel). */
	pvr_pack(&emit[0], PBESTATE_STATE_WORD0, s) {
		s.address_low = PVR_DEV_ADDR(b->dst_gpu);
	}
	pvr_pack(&emit[1], PBESTATE_STATE_WORD1, s) {
		s.address_high = PVR_DEV_ADDR(b->dst_gpu);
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
	    dsz * 4u > TQ_PDS_EVENT_CODE - TQ_PDS_EVENT_DATA || csz * 4u > TQ_PDS_KICK - TQ_PDS_EVENT_CODE)
		return false;
	memcpy(tq_pds.cpu + TQ_PDS_EVENT_DATA, data, dsz * 4u);
	memcpy(tq_pds.cpu + TQ_PDS_EVENT_CODE, code, csz * 4u);
	gl_test_tq_words("pbe state", emit, 2);
	gl_test_tq_words("pixel-event pds data", data, dsz);
	gl_test_tq_words("pixel-event pds code", code, csz);

	cmd[TQ_DW_EVENT_PIXEL_PDS_INFO] = pvr_cr_event_pixel_pds_info(1);
	pvr_pack(&w, CR_EVENT_PIXEL_PDS_DATA, r) {
		r.addr = PVR_DEV_ADDR(tq_pds.heap_off + TQ_PDS_EVENT_DATA);
	}
	cmd[TQ_DW_EVENT_PIXEL_PDS_DATA] = w;
	pvr_pack(&w, CR_EVENT_PIXEL_PDS_CODE, r) {
		r.addr = PVR_DEV_ADDR(tq_pds.heap_off + TQ_PDS_EVENT_CODE);
	}
	cmd[TQ_DW_EVENT_PIXEL_PDS_CODE] = w;

	/* the destination's PBE register words: linear, the whole surface,
	 * identity swizzle (pvr_get_format_swizzle of R8G8B8A8_UNORM) */
	pvr_pbe_reg_words_linear_rgba(b->dst_w, b->dst_h, b->dst_w, pbe);
	put64(cmd, TQ_DW_PBE_WORD0_MRT0, pbe[0]);
	put64(cmd, TQ_DW_PBE_WORD0_MRT0 + 2, pbe[1]);
	return true;
}

#ifndef CONFIG_GL_TEST_PVR_TQ_FILL
static uint32_t float_bits(float f)
{
	uint32_t u;

	memcpy(&u, &f, sizeof(u));
	return u;
}

/* The fragment program, its kick, its shared registers and the program
 * that loads them; the background object's registers (Mesa
 * pvr_3d_copy_blit_core's source branch, pvr_setup_hwbg_object). */
static bool tq_background(const struct gl_test_tq_blit *b, uint32_t *cmd)
{
	const struct pvr_pds_dma_kick dma = { .address = tq_gen.gpu, .dwords = TQ_SH_COUNT, .dest_offset = 0 };
	struct pvr_pds_render_color_upload_info tex_info;
	struct pvr_pds_render_kick_usc_info kick_info;
	uint32_t kick_data[8], kick_code[2], tex_data[4], tex_code[4];
	uint32_t *sh = (uint32_t *)tq_gen.cpu;
	uint64_t bgnd[3];

	memcpy(tq_usc_bo.cpu, tq_usc, sizeof(tq_usc));
	gl_test_tq_clean(tq_usc_bo.cpu, TQ_BLOCK_BYTES);

	/* pvr_transfer_frag_store_entry_data_create: data, the code behind it */
	memset(kick_data, 0, sizeof(kick_data));
	memset(kick_code, 0, sizeof(kick_code));
	if (pvr_pds_render_kick_usc_program(tq_usc_bo.heap_off, TQ_USC_TEMPS, PVR_PDS_RENDER_SAMPLE_RATE_INSTANCE,
					    kick_data, kick_code, &kick_info) != 0 ||
	    kick_info.data_size_dw > 8u || kick_info.code_size_dw > 2u ||
	    (kick_info.data_size_dw + kick_info.code_size_dw) * 4u > TQ_PDS_TEX_DATA - TQ_PDS_KICK)
		return false;
	memcpy(tq_pds.cpu + TQ_PDS_KICK, kick_data, kick_info.data_size_dw * 4u);
	memcpy(tq_pds.cpu + TQ_PDS_KICK + kick_info.data_size_dw * 4u, kick_code, kick_info.code_size_dw * 4u);
	gl_test_tq_words("kick-usc pds data", kick_data, kick_info.data_size_dw);
	gl_test_tq_words("kick-usc pds code", kick_code, kick_info.code_size_dw);

	/* the shared registers: image and sampler state, then the constants */
	memset(sh, 0, TQ_SH_COUNT * 4u);
	/* pvr_arch_pack_tex_state: VK_FORMAT_R8G8B8A8_UNORM, linear, 2D, one
	 * level, the stride in texels */
	pvr_pack(&sh[TQ_SH_IMAGE], TEXSTATE_IMAGE_WORD0, w0) {
		w0.textype = ROGUE_TEXSTATE_TEXTYPE_STRIDE;
		w0.texformat = ROGUE_TEXSTATE_FORMAT_U8U8U8U8;
		w0.smpcnt = 0;
		w0.swiz0 = ROGUE_TEXSTATE_SWIZ_SRCCHAN_0;
		w0.swiz1 = ROGUE_TEXSTATE_SWIZ_SRCCHAN_1;
		w0.swiz2 = ROGUE_TEXSTATE_SWIZ_SRCCHAN_2;
		w0.swiz3 = ROGUE_TEXSTATE_SWIZ_SRCCHAN_3;
		w0.width = b->src_w - 1u;
		w0.height = b->src_h - 1u;
	}
	pvr_pack(&sh[TQ_SH_IMAGE + 2u], TEXSTATE_STRIDE_IMAGE_WORD1, w1) {
		w1.stride = b->src_w - 1u;
		w1.num_mip_levels = 1;
		w1.mipmaps_present = false;
		w1.texaddr = PVR_DEV_ADDR(b->src_gpu);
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
	sh[TQ_SH_FLOATS + 0u] = float_bits((float)b->src_w / (float)b->dst_w);
	sh[TQ_SH_FLOATS + 1u] = float_bits(0.0f);
	sh[TQ_SH_FLOATS + 2u] = float_bits((float)b->src_h / (float)b->dst_h);
	sh[TQ_SH_FLOATS + 3u] = float_bits(0.0f);
	gl_test_tq_clean(tq_gen.cpu, TQ_BLOCK_BYTES);
	gl_test_tq_words("shared registers", sh, TQ_SH_COUNT);

	/* pvr_pds_unitex: one texture DMA of all 24, no uniform program */
	memset(tex_data, 0, sizeof(tex_data));
	memset(tex_code, 0, sizeof(tex_code));
	if (pvr_pds_render_dma_program(&dma, 1, 0, tex_data, tex_code, &tex_info) != 0 || tex_info.data_size_dw > 4u ||
	    tex_info.code_size_dw > 4u)
		return false;
	memcpy(tq_pds.cpu + TQ_PDS_TEX_DATA, tex_data, tex_info.data_size_dw * 4u);
	memcpy(tq_pds.cpu + TQ_PDS_TEX_CODE, tex_code, tex_info.code_size_dw * 4u);
	gl_test_tq_words("texture-state pds data", tex_data, tex_info.data_size_dw);
	gl_test_tq_words("texture-state pds code", tex_code, tex_info.code_size_dw);

	/* pvr_setup_hwbg_object: the shared registers in units of 16, the
	 * texture-state data rounded up to and counted in units of 4 dwords,
	 * the PDS temporaries in units of 4 */
	pvr_cr_pds_bgnd(tq_pds.heap_off + TQ_PDS_KICK, tq_pds.heap_off + TQ_PDS_TEX_CODE,
			tq_pds.heap_off + TQ_PDS_TEX_DATA, (TQ_SH_COUNT + 15u) / 16u,
			(tex_info.data_size_dw + 3u) / 4u, (tex_info.temps_used + 3u) / 4u, bgnd);
	put64(cmd, TQ_DW_PDS_BGND0_BASE, bgnd[0]);
	put64(cmd, TQ_DW_PDS_BGND1_BASE, bgnd[1]);
	put64(cmd, TQ_DW_PDS_BGND3_SIZEINFO, bgnd[2]);
	cmd[TQ_DW_ISP_BGOBJVALS] = pvr_cr_isp_bgobjvals(true, false, 0);
	return true;
}
#endif /* !CONFIG_GL_TEST_PVR_TQ_FILL */

uint32_t gl_test_pvr_tq_body(const struct gl_test_tq_blit *b, uint32_t *cmd, uint32_t max_bytes)
{
	struct pvr_render_static st;
	uint32_t w, off[3];

	if (!b || !cmd || max_bytes < GL_TEST_TQ_BODY_BYTES || b->dst_w == 0 || b->dst_h == 0 || b->src_w == 0 ||
	    b->src_h == 0 || pvr_render_static_get(&st) != 0)
		return 0;
	if (!tq_blocks) {
		if (pvr_render_alloc(PVR_RENDER_HEAP_PDS, TQ_BLOCK_BYTES, &tq_pds) != 0 ||
		    pvr_render_alloc(PVR_RENDER_HEAP_USC, TQ_BLOCK_BYTES, &tq_usc_bo) != 0 ||
		    pvr_render_alloc(PVR_RENDER_HEAP_GENERAL, TQ_BLOCK_BYTES, &tq_gen) != 0)
			return 0;
		tq_blocks = true;
	}
	memset(cmd, 0, GL_TEST_TQ_BODY_BYTES);
	memset(tq_pds.cpu, 0, TQ_BLOCK_BYTES);

	if (!tq_end_of_tile(b, &st, cmd))
		return 0;
#ifdef CONFIG_GL_TEST_PVR_TQ_FILL
	/* Mesa's fill: no background object (CR_ISP_BGOBJVALS and the three
	 * background words stay 0), the colour in the clear registers
	 * (pvr_pack_clear_color of R8G8B8A8_UNORM: one packed dword) */
	cmd[TQ_DW_ISP_BGOBJVALS] = pvr_cr_isp_bgobjvals(false, false, 0);
	cmd[TQ_DW_USC_CLEAR_REGISTER0] = GL_TEST_TQ_FILL_RGBA;
#else
	if (!tq_background(b, cmd))
		return 0;
#endif
	gl_test_tq_clean(tq_pds.cpu, TQ_BLOCK_BYTES);

	/* pvr_isp_tiles: the destination in tiles from the origin, no tile
	 * pairing (pvr_pbe_setup leaves PVR_PAIRED_TILES_NONE) */
	pvr_pack(&w, CR_ISP_MTILE_SIZE, r) {
		r.x = (b->dst_w + TQ_TILE - 1u) / TQ_TILE;
		r.y = (b->dst_h + TQ_TILE - 1u) / TQ_TILE;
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
		r.xmax = b->dst_w - 1u;
		r.ymax = b->dst_h - 1u;
	}
	cmd[TQ_DW_FRAG_SCREEN] = w;

	off[0] = tq_pds.heap_off;
	off[1] = tq_usc_bo.heap_off;
	off[2] = tq_gen.heap_off;
	gl_test_tq_words("heap offsets pds usc general", off, 3);
#ifndef CONFIG_GL_TEST_PVR_TQ_FILL
	gl_test_tq_words("usc program", tq_usc, TQ_USC_DWORDS);
#endif
	gl_test_tq_words("body", cmd, TQ_DW_COUNT);
	return GL_TEST_TQ_BODY_BYTES;
}
