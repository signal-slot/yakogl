// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
/* ---- case 262: vertex and fragment shader cost together (vsfscost) --------
 * Included by gl_test.c after the other .inc cases (it uses that file's static
 * helpers and is built wherever gl_test.c is, with no build-file change).
 *
 * Map line layers on the GC7000UL cost much more with a long vertex shader
 * and a fragment shader that does real work than with either alone, and
 * making the lines thinner did not help. This case measures the GPU time of
 * one draw of VFC_NQ quads (two triangles each, quad indices 0,1,2,1,3,2)
 * into a 512x512 RGBA8 texture, over a grid of:
 *
 *   - the vertex shader: T, one matrix (a few instructions); L, a stand-in of
 *     the Mapbox line shader's shape (header and property blocks, a branch
 *     per property, int / 256 colour decode; the shape of
 *     tests/pvr_line_vs_cost.rs, not Mapbox's text); C<n>, a chain of n
 *     maths steps on a uniform (long and few temporaries);
 *   - the fragment shader: a chain of K steps
 *     a = sqrt(abs(a * a.yzwx + a.zwxy)) + 1.0 / (abs(a) + 1.5) on a uniform;
 *   - 0, 1, 3 or 7 vec4 varyings (written by the vertex shader, read by
 *     the fragment shader);
 *   - the quad: zero (no area), thin0 (0.125 px tall, between pixel centres:
 *     rasterised, no pixel), thin1 (0.125 px over the centres: one row of 8
 *     pixels), wide2 (8x2 px), big (64x64 px, as many quads as give wide2's
 *     pixels).
 *
 * Every vertex shader reads the same two attributes from one buffer
 * (FLOAT2 position, SHORT2 integer) so the front end's work is the same in
 * every arm. Each arm runs once to warm up, then VFC_REPS times, each between
 * two glFinish calls, with the driver's counters read around it. One line an
 * arm: "gl_test: vsfscost <vs> r<rows> k<K> <quad>: <tris> tris, <px> px,
 * busy <us> us min, <ns> ns/tri, <cyc> cyc, wall <ms> ms, rd <bytes> B" and
 * the PE/SH/RA profile counters of each repetition. busy, cyc and rd (the
 * bytes the GPU read from memory, HI READ_BYTES8 times GC_HI_COUNT_BYTES) are those of the
 * repetition with the shortest busy time; wall is the shortest of all. A
 * draw of this case reads far less than the 4 GiB that rd holds. PASS when no
 * GL error is raised; the numbers are a log only. GC7000UL (Zephyr) only, SKIP
 * elsewhere. Not in the set; by number.
 *
 * VSFSCOST_NXP_WINDOW (off by default) runs each arm under today's
 * vertex-window words and then under NXP's; how it is selected and how its
 * lines read is in gl_test.c's description of case 262. It compares the two on
 * the i.MX 8M Plus only: on the i.MX 8M Nano NXP's words are the default, so
 * both runs write the same words there.
 * tests/gc_vsfscost_window.rs checks on the host what the two runs write; it
 * reads this file's table vfc_words and its shader text.
 *
 * The STM32MP257F-DK image has two arms more, at the end of the list, with the
 * shape of glmark2 terrain's own draw (issue #1281): a vertex program of about
 * 83 instructions and a fragment program of about 118, 5 vec4 varyings, and
 * one draw of VFC_NQ quads that share their vertices in a grid of VFC_GW x
 * VFC_GH cells of 2x1 px, so every triangle covers one pixel and there are two
 * pixels behind a vertex. They ask how many bytes an executed instruction
 * costs in a draw of that shape. The programs are synthetic (vfc_terrain_vs,
 * vfc_terrain_fs), not glmark2's text. Their lines have the form above:
 *
 *   - "terrain r5 k0 grid": the fragment program reads no texture;
 *   - "terraintex r5 k0 grid": it reads a 64x64 mipmapped texture five times,
 *     with maths in place of the other arm's computed layers, so that the two
 *     are about equally long.
 *
 * k0 says only that there is no chain of steps. Before each arm
 * "gl_test: vsfscost <vs> size: <n> vertex, <n> fragment instructions" gives
 * the sizes as the image's compiler counts them (16 bytes an instruction);
 * tests/gc_vsfscost_window.rs prints the same on the host and keeps them near
 * terrain's. Terrain itself draws without indices, six vertices a quad: here
 * the vertex program runs between once a vertex and once an index.
 * CONFIG_GL_TEST_MP2_VSFS_TERRAIN=y runs these two arms without the rest of the
 * grid, which has arms that hang the DK's GPU, and with them:
 *
 *   - a third arm, "terrainvtf r5 k0 list", closer to terrain's draw: its
 *     vertex count (VFC_LW x VFC_LH cells of six vertices, 393216) as a triangle
 *     list without indices, into an 800x600 RGBA8 texture with a 16-bit depth
 *     renderbuffer and the depth test on, cells of VFC_LCW x VFC_LCH px (196608
 *     2x2 quads, computed on the host: about as many as terrain's). The
 *     vertex program (vfc_terrain_vtf_vs, synthetic) reads two textures; the
 *     fragment program is terraintex's. The target is cleared before each draw,
 *     between two glFinish calls that the measurement does not include;
 *   - VFC_DRAWS timed draws in a row in each arm instead of VFC_REPS, so that
 *     a draw slow every 2nd or 4th time shows. After the arm's draws, one line
 *     a draw, in draw order: "gl_test: vsfscost <vs> r<rows> k<K> <quad>:
 *     draw <n>: busy <us> us, rd <bytes> B". The line of the arm follows, its
 *     busy the shortest of them all; its counters are those of the first three.
 *
 * CONFIG_GL_TEST_MP2_VSFS_RING=y (with the option above) first asks whether
 * terrainvtf's draw is slow at some positions of a running count: the sum, over
 * all draws, of vertices x vertex outputs (the position and the varyings,
 * VS_OUTPUT_COUNT), modulo 32. Every draw of terrainvtf adds 0 to it, so that
 * arm stays at one position. The sweeps (vfc_sweeps) put a padding draw before
 * each large draw: pad points (GL_POINTS) of a vertex program with one output,
 * the position (no gl_PointSize, which would be a second), which add pad. Their
 * z is the far plane's, so the depth test drops every pixel. A sweep is:
 *
 *   - one large draw to warm up;
 *   - VFC_PASSES passes of VFC_POS timed large draws, each after the clear, the
 *     padding draw and a glFinish, none of which the measurement includes.
 *
 * The sweeps, in order: terrainvtf with its own 6 outputs at pad 1 (32 positions
 * a pass, one step apart); the same at pad 32 (the control: every draw at one
 * position); its vertex program changed to 2, 4 and 8 outputs, pad 1; and a
 * short vertex program (T with 5 varyings) with 6 outputs, pad 1. A line a draw,
 * printed after each pass: "gl_test: vsfscost ring <vs> o<outputs> pad<pad>:
 * pass <p> draw <n>: sum <s>, busy <us> us, rd <bytes> B", with s the sum
 * modulo 32 just before the large draw. The sum starts at 0 with the sweeps'
 * first draw: what the GPU drew since its reset, before that, shifts every s of
 * a boot by one constant. The case's clears are fills of the resolve engine and
 * add nothing. tests/gc_vsfscost_window.rs runs this file on the host and
 * checks every printed sum against the draws in the command stream.
 *
 * About 400 large draws, 0.14 s each at the speed the arm had before: about a
 * minute, and 0.4 s more for each slow one. A pass that could outlast
 * CONFIG_YAKOGL_STM32MP2_LIFETIME_S is not started: the case then says so and
 * fails. The three arms follow as without the option.
 * ------------------------------------------------------------------------- */
#if defined(GL_TEST_VIVANTE) && defined(__ZEPHYR__)
#include <gc_render.h>
#include "hw/state_hi.xml.h"

#define VFC_W    512u   /* target width and height */
#define VFC_NQ   8192u  /* quads a draw */
#define VFC_QL   8u     /* quad length in pixels (zero, thin, wide2) */
#define VFC_BIG  64u    /* big quad side */
#define VFC_REPS 3u
#define VFC_SRC  6144u  /* the longest source */

#ifndef VSFSCOST_NXP_WINDOW
#define VSFSCOST_NXP_WINDOW 0
#endif
#if VSFSCOST_NXP_WINDOW
#if !defined(GL_TEST_KNOBS) || defined(CONFIG_YAKOGL_STM32MP2)
#error "VSFSCOST_NXP_WINDOW needs the library's test knobs and the GC7000UL"
#endif
extern int gc_debug_set_loop_hang(int mode); /* src/core/gpu/vivante/knob_loop_hang.rs */
/* the words an arm is run under, in this order: the hang knob's mode and name */
static const struct {
	int mode;
	const char *name;
} vfc_words[] = {
	{ 0, "ours" },
	{ 4, "nxp" },
};
#define VFC_NWORDS (sizeof(vfc_words) / sizeof(vfc_words[0]))
#define VFC_LINE   "gl_test: vsfscost words=%s "
#define VFC_WORDS  vfc_words[run % VFC_NWORDS].name,
#else
#define VFC_NWORDS 1u
#define VFC_LINE   "gl_test: vsfscost "
#define VFC_WORDS
#endif

/* the two arms of terrain's shape (the head of this file): the DK's image */
#ifdef CONFIG_YAKOGL_STM32MP2
#define VFC_TERRAIN 1
#else
#define VFC_TERRAIN 0
#endif
/* every draw's line and the non-indexed arm: only with the option */
#if VFC_TERRAIN && defined(CONFIG_GL_TEST_MP2_VSFS_TERRAIN)
#define VFC_LISTARM 1
#define VFC_DRAWS   16u /* timed draws in a row of a terrain arm */
#else
#define VFC_LISTARM 0
#endif
/* the sweep over the running vertex-output count: only with its option */
#if VFC_LISTARM && defined(CONFIG_GL_TEST_MP2_VSFS_RING)
#define VFC_RING    1
#define VFC_POS     32u /* positions: the sum is printed modulo this */
#define VFC_PASSES  2u  /* times a sweep goes over them */
#define VFC_PASS_S  25u /* seconds a pass and the three arms may need, every draw slow */
#else
#define VFC_RING 0
#endif

enum vfc_vs { VFC_VS_T, VFC_VS_L, VFC_VS_C10, VFC_VS_C20, VFC_VS_C40, VFC_VS_COUNT,
	      VFC_VS_TERRAIN = VFC_VS_COUNT, VFC_VS_TERRAINTEX, VFC_VS_TERRAINVTF, VFC_VS_ALL };
enum vfc_sz { VFC_ZERO, VFC_THIN0, VFC_THIN1, VFC_WIDE2, VFC_BIGQ, VFC_SZ_COUNT, VFC_GRID = VFC_SZ_COUNT, VFC_LIST, VFC_SZ_ALL };
static const char *const vfc_vs_name[VFC_VS_ALL] = { "T", "L", "C10", "C20", "C40", "terrain", "terraintex", "terrainvtf" };
static const char *const vfc_sz_name[VFC_SZ_ALL] = { "zero", "thin0", "thin1", "wide2", "big", "grid", "list" };
static const uint8_t vfc_ks[] = { 0, 3, 10, 20 };
#define VFC_NK (sizeof(vfc_ks) / sizeof(vfc_ks[0]))

struct vfc_vtx {
	float x, y;
	int16_t ax, ay;
};
static struct vfc_vtx vfc_v[VFC_NQ * 4u];
static uint16_t vfc_i[VFC_NQ * 6u];
static char vfc_vsrc[VFC_SRC], vfc_fsrc[VFC_SRC];

static const char vfc_step[] = "    a = sqrt(abs(a * a.yzwx + a.zwxy)) + 1.0 / (abs(a) + 1.5);\n";

static int vfc_cat(char *buf, int at, const char *s)
{
	int n = snprintf(buf + at, VFC_SRC - (size_t)at, "%s", s);

	return n < 0 || at + n >= (int)VFC_SRC ? (int)VFC_SRC : at + n;
}

static void vfc_rows_decl(char *buf, int *at, const char *dir, unsigned rows)
{
	char line[40];

	for (unsigned r = 0; r < rows; r++) {
		snprintf(line, sizeof(line), "%s vec4 v%u;\n", dir, r);
		*at = vfc_cat(buf, *at, line);
	}
}

/* the line shader's stand-in: tests/pvr_line_vs_cost.rs LINE_VS's shape,
 * its inputs taken from the common attributes */
static const char vfc_line_body[] =
	"layout(std140) uniform Header { uvec4 header[3]; } u_h;\n"
	"layout(std140) uniform Props { vec4 props[64]; } u_p;\n"
	"uniform vec4 u_fallback;\n"
	"vec2 unpack_float(const float packedValue) {\n"
	"    int packedIntValue = int(packedValue);\n"
	"    int v0 = packedIntValue / 256;\n"
	"    return vec2(v0, packedIntValue - v0 * 256);\n"
	"}\n"
	"vec4 decode_color(const vec2 e) { return vec4(unpack_float(e[0]), unpack_float(e[1])); }\n"
	"vec4 readColor(uint base, bool dd, uint off, vec4 fb) {\n"
	"    if (!dd) return fb;\n"
	"    vec4 v = u_p.props[base + off];\n"
	"    return decode_color(v.xy);\n"
	"}\n"
	"float readFloat(uint base, bool dd, uint off, float fb) {\n"
	"    if (!dd) return fb;\n"
	"    vec4 s = u_p.props[base + off];\n"
	"    return s.x + s.y;\n"
	"}\n";

static const char vfc_line_main[] =
	"    ivec2 a_pos = a_aux;\n"
	"    float a_feature_index = float(a_aux.x & 7);\n"
	"    uint mask = u_h.header[0][0];\n"
	"    uint blockSize = u_h.header[0][2];\n"
	"    uint base = uint(a_feature_index) * blockSize;\n"
	"    vec4 c = readColor(base, (mask & (1u << 0u)) != 0u, u_h.header[0][3], u_fallback);\n"
	"    vec4 f = vec4(\n"
	"        readFloat(base, (mask & (1u << 1u)) != 0u, u_h.header[1][0], u_fallback.x),\n"
	"        readFloat(base, (mask & (1u << 2u)) != 0u, u_h.header[1][1], u_fallback.y),\n"
	"        readFloat(base, (mask & (1u << 3u)) != 0u, u_h.header[1][2], u_fallback.z),\n"
	"        readFloat(base, (mask & (1u << 4u)) != 0u, u_h.header[1][3], u_fallback.w));\n"
	"    uint p = uint(a_pos.y);\n"
	"    vec4 i = vec4(float(a_pos.x / 256), float(a_pos.x / -256), float(p / 256u), float(p % 256u));\n"
	"    vec4 m = vec4(float(a_pos.x % 256), float(a_pos.y / 3), float(a_pos.y % 3), float(a_pos.x / 1));\n"
	"    vec4 a = (c + f + i + m) * float(u_h.header[2].x);\n";

/* the vertex shader of kind vs with rows varyings */
static void vfc_make_vs(unsigned vs, unsigned rows)
{
	char *b = vfc_vsrc;
	int at = 0;

	at = vfc_cat(b, at, "#version 300 es\nprecision highp float;\nuniform mat4 u_m;\nuniform float u_z;\n"
			    "uniform vec4 u_a;\nin vec2 a_xy;\nin ivec2 a_aux;\n");
	vfc_rows_decl(b, &at, "out", rows);
	if (vs == VFC_VS_L)
		at = vfc_cat(b, at, vfc_line_body);
	at = vfc_cat(b, at, "void main() {\n");
	if (vs == VFC_VS_L) {
		at = vfc_cat(b, at, vfc_line_main);
	} else {
		const unsigned n = vs == VFC_VS_C10 ? 10u : vs == VFC_VS_C20 ? 20u : vs == VFC_VS_C40 ? 40u : 0u;

		at = vfc_cat(b, at, "    vec4 a = u_a + u_z * vec4(vec2(a_aux), a_xy);\n");
		for (unsigned k = 0; k < n; k++)
			at = vfc_cat(b, at, vfc_step);
	}
	for (unsigned r = 0; r < rows; r++) {
		char line[64];

		snprintf(line, sizeof(line), "    v%u = a + vec4(%u.0, a_xy, 1.0);\n", r, r);
		at = vfc_cat(b, at, line);
	}
	at = vfc_cat(b, at, "    gl_Position = u_m * vec4(a_xy, 0.0, 1.0) + u_z * a;\n}\n");
	(void)at;
}

/* the fragment shader of K steps with rows varyings */
static void vfc_make_fs(unsigned k, unsigned rows)
{
	char *b = vfc_fsrc;
	int at = 0;

	at = vfc_cat(b, at, "#version 300 es\nprecision highp float;\nuniform vec4 u_b;\n");
	vfc_rows_decl(b, &at, "in", rows);
	at = vfc_cat(b, at, "out vec4 o;\nvoid main() {\n    vec4 a = u_b");
	for (unsigned r = 0; r < rows; r++) {
		char t[16];

		snprintf(t, sizeof(t), " + v%u", r);
		at = vfc_cat(b, at, t);
	}
	at = vfc_cat(b, at, ";\n");
	for (unsigned s = 0; s < k; s++)
		at = vfc_cat(b, at, vfc_step);
	at = vfc_cat(b, at, "    o = a;\n}\n");
	(void)at;
}

#if VFC_TERRAIN
#define VFC_GW     128u /* the grid's cells: VFC_GW * VFC_GH is VFC_NQ */
#define VFC_GH     64u
#define VFC_TEXW   64u  /* the sampled texture's side */
#define VFC_LEVELS 7u   /* its levels, 64x64 to 1x1 */
BUILD_ASSERT(VFC_GW * VFC_GH == VFC_NQ);
#define VFC_LW     256u /* the non-indexed arm's cells: glmark2 terrain's grid */
#define VFC_LH     256u
#define VFC_LCW    3u   /* a cell's pixels */
#define VFC_LCH    2u
#define VFC_LROWS  16u  /* rows of cells an upload */
#define VFC_LTW    800u /* its target */
#define VFC_LTH    600u
#define VFC_MAPW   256u /* the side of the two textures its vertex program reads */
BUILD_ASSERT(VFC_LW * VFC_LROWS * 6u <= VFC_NQ * 4u); /* an upload fits vfc_v */

/* what comes before vfc_terrain_fs, which begins after the version line */
static const char *const vfc_terrain_head[] = {
	"#version 300 es\n",
	"#version 300 es\n#define LAYER_TEXTURE\n",
};

/* A height from a few waves, its slope from two more heights, a tangent frame
 * and the view vector: a_aux is the vertex's place in the grid. */
static const char vfc_terrain_vs[] =
	"#version 300 es\n"
	"precision highp float;\n"
	"uniform mat4 u_m;\n"
	"uniform float u_z;\n"
	"uniform vec4 u_a;\n"
	"in vec2 a_xy;\n"
	"in ivec2 a_aux;\n"
	"out vec4 v0;\n"
	"out vec4 v1;\n"
	"out vec4 v2;\n"
	"out vec4 v3;\n"
	"out vec4 v4;\n"
	"float hill(vec2 p) {\n"
	"    vec4 w = abs(fract(p.xyxy * vec4(0.11, 0.07, 0.31, 0.23) + u_a) - 0.5);\n"
	"    return dot(w * w, vec4(4.0, 3.0, 1.5, 0.75));\n"
	"}\n"
	"void main() {\n"
	"    vec2 g = vec2(a_aux);\n"
	"    float h = hill(g);\n"
	"    vec3 t = normalize(vec3(1.0, 0.0, hill(g + vec2(1.0, 0.0)) - h));\n"
	"    vec3 b = normalize(vec3(0.0, 1.0, hill(g + vec2(0.0, 1.0)) - h));\n"
	"    vec3 n = cross(t, b);\n"
	"    vec4 p = vec4(a_xy, h, 1.0);\n"
	"    vec3 eye = vec3(256.0, -64.0, 90.0) - p.xyz;\n"
	"    v0 = vec4(t, g.x * 0.13);\n"
	"    v1 = vec4(b, g.y * 0.13);\n"
	"    v2 = vec4(n, h);\n"
	"    v3 = vec4(eye, dot(eye, eye));\n"
	"    v4 = vec4(g * u_a.xy, g.yx * u_a.zw);\n"
	"    gl_Position = u_m * vec4(a_xy, 0.0, 1.0) + u_z * p;\n"
	"}\n";

/* A height and a normal from two textures, the normal and the tangent frame
 * turned by the matrix, and the view vector. */
static const char vfc_terrain_vtf_vs[] =
	"#version 300 es\n"
	"precision highp float;\n"
	"uniform mat4 u_m;\n"
	"uniform float u_z;\n"
	"uniform vec4 u_a;\n"
	"uniform sampler2D u_height;\n"
	"uniform sampler2D u_bump;\n"
	"in vec2 a_xy;\n"
	"in ivec2 a_aux;\n"
	"out vec4 v0;\n"
	"out vec4 v1;\n"
	"out vec4 v2;\n"
	"out vec4 v3;\n"
	"out vec4 v4;\n"
	"void main() {\n"
	"    vec2 g = vec2(a_aux);\n"
	"    vec2 uv = g * 0.00390625;\n"
	"    float h = texture(u_height, uv).x * u_a.w + u_a.x;\n"
	"    vec4 bump = texture(u_bump, uv) * 2.0 - 1.0;\n"
	"    vec3 n = normalize((u_m * vec4(bump.xyz, 0.0)).xyz + u_a.xyz);\n"
	"    vec3 t = normalize((u_m * vec4(1.0, u_a.y, 0.0, 0.0)).xyz);\n"
	"    vec3 b = normalize(cross(n, t));\n"
	"    vec4 p = vec4(a_xy, 0.0, 1.0) + vec4(n * h, 0.0);\n"
	"    vec3 eye = vec3(256.0, -64.0, 90.0) - p.xyz;\n"
	"    v0 = vec4(t, g.x * 0.13);\n"
	"    v1 = vec4(b, g.y * 0.13);\n"
	"    v2 = vec4(n, h);\n"
	"    v3 = vec4(eye, dot(eye, eye));\n"
	"    v4 = vec4(g * u_a.xy, g.yx * u_a.zw);\n"
	"    gl_Position = u_m * vec4(a_xy, 0.0, 1.0) + u_z * p;\n"
	"}\n";

/* Five layers, a bumped normal, one light with a highlight, and haze. */
static const char vfc_terrain_fs[] =
	"precision highp float;\n"
	"uniform vec4 u_b;\n"
	"uniform sampler2D u_tex;\n"
	"in vec4 v0;\n"
	"in vec4 v1;\n"
	"in vec4 v2;\n"
	"in vec4 v3;\n"
	"in vec4 v4;\n"
	"out vec4 o;\n"
	"vec4 layer(vec2 uv) {\n"
	"#ifdef LAYER_TEXTURE\n"
	"    vec4 c = texture(u_tex, uv);\n"
	"    return c * c.wzyx + u_b + uv.xyxy;\n"
	"#else\n"
	"    vec4 c = fract(uv.xyyx * u_b);\n"
	"    return c + u_b;\n"
	"#endif\n"
	"}\n"
	"void main() {\n"
	"    vec2 uv = vec2(v0.w, v1.w);\n"
	"    vec3 bump = layer(uv * 3.0).xyz * 2.0 - 1.0;\n"
	"    vec4 grass = layer(uv);\n"
	"    vec4 rock = layer(uv * 1.7 + v4.xy);\n"
	"    vec4 mask = layer(v4.zw);\n"
	"    vec4 gloss = layer(uv.yx * 0.6);\n"
	"    vec4 base = mix(grass, rock, clamp(mask.x + v2.w * 0.1, 0.0, 1.0));\n"
	"    vec3 n = normalize(v0.xyz * bump.x + v1.xyz * bump.y + v2.xyz * bump.z);\n"
	"    vec3 e = normalize(v3.xyz);\n"
	"    vec3 l = vec3(40.0, 90.0, 120.0) - v3.xyz;\n"
	"    float d = length(l);\n"
	"    l /= d;\n"
	"    float fall = max(1.0 - d * 0.002, 0.0);\n"
	"    float lit = max(dot(n, l), 0.0);\n"
	"    float back = max(dot(n, -l) * 0.5 + 0.5, 0.0);\n"
	"    vec3 hv = normalize(l + e);\n"
	"    float shine = pow(max(dot(n, hv), 0.001), 12.0 + gloss.w * 20.0) * gloss.x;\n"
	"    vec3 c = base.xyz * (u_b.xyz + fall * mix(vec3(back), vec3(lit), vec3(0.75, 0.5, 0.25)));\n"
	"    c += shine * fall * vec3(0.9, 0.8, 0.7);\n"
	"    float haze = exp2(-v3.w * 0.00001);\n"
	"    c = mix(u_b.wzy, c, clamp(haze, 0.0, 1.0));\n"
	"    o = vec4(sqrt(abs(c)), base.w);\n"
	"}\n";

/* shc_backend.compile, which also notes the size of what it compiled */
extern const struct shc_backend *g_shaderc;
static const struct shc_backend *vfc_shc;
static uint32_t vfc_size[2]; /* instructions: vertex, fragment */

static int vfc_compile(enum shc_stage stage, const char *glsl, struct shc_shader *out, char *log, size_t log_sz)
{
	const int rc = vfc_shc->compile(stage, glsl, out, log, log_sz);

	if (!rc)
		vfc_size[stage == SHC_STAGE_FRAGMENT] = out->usc_dw / 4u;
	return rc;
}

/* the program of vsrc and vfc_fsrc, its sizes printed after name; 0 when it failed */
static GLuint vfc_sized_program(const char *name, const char *vsrc)
{
	static struct shc_backend be;
	GLuint prog, sh[2];

	prog = link_program(vsrc, vfc_fsrc);
	vfc_shc = g_shaderc;
	if (!prog || !vfc_shc || !vfc_shc->compile)
		return prog;
	/* the same two texts once more, through the wrapper */
	be = *vfc_shc;
	be.compile = vfc_compile;
	vfc_size[0] = vfc_size[1] = 0;
	g_shaderc = &be;
	sh[0] = compile(GL_VERTEX_SHADER, vsrc);
	sh[1] = compile(GL_FRAGMENT_SHADER, vfc_fsrc);
	g_shaderc = vfc_shc;
	glDeleteShader(sh[0]);
	glDeleteShader(sh[1]);
	pr_info("gl_test: vsfscost %s size: %u vertex, %u fragment instructions\n", name, vfc_size[0], vfc_size[1]);
	return prog;
}

/* the program of vs, one of the terrain arms, its sizes printed; 0 when it failed */
static GLuint vfc_terrain_program(unsigned vs)
{
	/* terrainvtf's fragment program is terraintex's */
	const bool vtf = vs == VFC_VS_TERRAINVTF;
	int at = vfc_cat(vfc_fsrc, 0, vfc_terrain_head[vs == VFC_VS_TERRAIN ? 0 : 1]);

	(void)vfc_cat(vfc_fsrc, at, vfc_terrain_fs);
	return vfc_sized_program(vfc_vs_name[vs], vtf ? vfc_terrain_vtf_vs : vfc_terrain_vs);
}

/* the grid into vb and ib; *px the pixels it covers */
static void vfc_terrain_geometry(GLuint vb, GLuint ib, uint32_t *px)
{
	uint32_t n = 0;

	for (uint32_t y = 0; y <= VFC_GH; y++)
		for (uint32_t x = 0; x <= VFC_GW; x++)
			vfc_v[y * (VFC_GW + 1u) + x] = (struct vfc_vtx){
				(float)(x * 2u), (float)y, (int16_t)x, (int16_t)y,
			};
	for (uint32_t y = 0; y < VFC_GH; y++)
		for (uint32_t x = 0; x < VFC_GW; x++) {
			const uint16_t a = (uint16_t)(y * (VFC_GW + 1u) + x), b = (uint16_t)(a + VFC_GW + 1u);
			const uint16_t q[6] = { a, (uint16_t)(a + 1u), b, (uint16_t)(a + 1u), (uint16_t)(b + 1u), b };

			for (unsigned c = 0; c < 6u; c++)
				vfc_i[n++] = q[c];
		}
	glBindBuffer(GL_ARRAY_BUFFER, vb);
	glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)((VFC_GW + 1u) * (VFC_GH + 1u) * sizeof(struct vfc_vtx)), vfc_v,
		     GL_STATIC_DRAW);
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ib);
	glBufferData(GL_ELEMENT_ARRAY_BUFFER, sizeof(vfc_i), vfc_i, GL_STATIC_DRAW);
	*px = VFC_NQ * 2u;
}

/* the texture the terraintex arm reads, left bound to unit 0 */
static void vfc_terrain_texture(GLuint tex)
{
	static uint8_t texel[VFC_TEXW * VFC_TEXW * 4u];

	for (uint32_t i = 0; i < sizeof(texel); i++)
		texel[i] = (uint8_t)((i * 2654435761u) >> 24);
	glBindTexture(GL_TEXTURE_2D, tex);
	for (uint32_t l = 0; l < VFC_LEVELS; l++)
		glTexImage2D(GL_TEXTURE_2D, (GLint)l, GL_RGBA, (GLsizei)(VFC_TEXW >> l), (GLsizei)(VFC_TEXW >> l), 0,
			     GL_RGBA, GL_UNSIGNED_BYTE, texel);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_REPEAT);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_REPEAT);
}
#endif

#if VFC_LISTARM
/* the non-indexed arm's triangle list into vb; *px the pixels it covers */
static void vfc_list_geometry(GLuint vb, uint32_t *px)
{
	static const uint8_t corner[6][2] = { { 0, 0 }, { 1, 0 }, { 0, 1 }, { 1, 0 }, { 1, 1 }, { 0, 1 } };
	const uint32_t chunk = VFC_LW * VFC_LROWS * 6u;

	glBindBuffer(GL_ARRAY_BUFFER, vb);
	glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)(VFC_LW * VFC_LH * 6u * sizeof(struct vfc_vtx)), NULL,
		     GL_STATIC_DRAW);
	for (uint32_t y0 = 0; y0 < VFC_LH; y0 += VFC_LROWS) {
		uint32_t n = 0;

		for (uint32_t y = y0; y < y0 + VFC_LROWS; y++)
			for (uint32_t x = 0; x < VFC_LW; x++)
				for (unsigned c = 0; c < 6u; c++) {
					const uint32_t gx = x + corner[c][0], gy = y + corner[c][1];

					vfc_v[n++] = (struct vfc_vtx){
						(float)(gx * VFC_LCW), (float)(gy * VFC_LCH), (int16_t)gx, (int16_t)gy,
					};
				}
		glBufferSubData(GL_ARRAY_BUFFER, (GLintptr)(y0 / VFC_LROWS * chunk * sizeof(struct vfc_vtx)),
				(GLsizeiptr)(chunk * sizeof(struct vfc_vtx)), vfc_v);
	}
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	*px = VFC_LW * VFC_LCW * VFC_LH * VFC_LCH;
}

/* the two textures its vertex program reads, left bound to units 1 and 2 */
static void vfc_list_textures(const GLuint tex[2])
{
	static uint8_t texel[VFC_MAPW * VFC_MAPW * 4u];

	for (unsigned t = 0; t < 2u; t++) {
		for (uint32_t i = 0; i < sizeof(texel); i++)
			texel[i] = (uint8_t)(((i + t * 7919u) * 2654435761u) >> 24);
		glActiveTexture(GL_TEXTURE1 + t);
		glBindTexture(GL_TEXTURE_2D, tex[t]);
		glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, VFC_MAPW, VFC_MAPW, 0, GL_RGBA, GL_UNSIGNED_BYTE, texel);
		glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
		glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
	}
	glActiveTexture(GL_TEXTURE0);
}
#endif

/* one draw of an arm: nq quads */
static void vfc_draw(unsigned sz, uint32_t nq)
{
	if (sz == VFC_LIST)
		glDrawArrays(GL_TRIANGLES, 0, (GLsizei)(nq * 6u));
	else
		glDrawElements(GL_TRIANGLES, (GLsizei)(nq * 6u), GL_UNSIGNED_SHORT, NULL);
}

/* the non-indexed arm's target cleared, and finished, before one of its draws:
 * without it no fragment of the same grid passes the depth test again */
static void vfc_clear_before(unsigned sz)
{
	if (sz == VFC_LIST) {
		glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
		glFinish();
	}
}

#if VFC_RING
/* The padding draw's program: one vertex output, the position, at the far
 * plane, where the cleared depth keeps every pixel out. */
static const char vfc_pad_vs[] =
	"#version 300 es\n"
	"precision highp float;\n"
	"uniform mat4 u_m;\n"
	"in vec2 a_xy;\n"
	"void main() {\n"
	"    gl_Position = vec4((u_m * vec4(a_xy, 0.0, 1.0)).xy, 1.0, 1.0);\n"
	"}\n";
static const char vfc_pad_fs[] =
	"#version 300 es\n"
	"precision highp float;\n"
	"out vec4 o;\n"
	"void main() {\n"
	"    o = vec4(1.0);\n"
	"}\n";

static const struct vfc_sweep {
	uint8_t vs;   /* VFC_VS_TERRAINVTF, or VFC_VS_T for the short program */
	uint8_t rows; /* varyings: one output fewer than the draw has */
	uint8_t pad;  /* points of the padding draw */
} vfc_sweeps[] = {
	{ VFC_VS_TERRAINVTF, 5, 1 },
	{ VFC_VS_TERRAINVTF, 5, VFC_POS },
	{ VFC_VS_TERRAINVTF, 1, 1 },
	{ VFC_VS_TERRAINVTF, 3, 1 },
	{ VFC_VS_TERRAINVTF, 7, 1 },
	{ VFC_VS_T, 5, 1 },
};

/* src, a terrain program with the varyings v0 to v4, into buf with rows of them
 * (1 to 7). One too many becomes a plain variable: the vertex program adds it to
 * v0, the fragment program makes it from a varying it has. One more is made from
 * an earlier one, and read. */
static void vfc_with_rows(char *buf, const char *src, bool fragment, unsigned rows)
{
	static const char body[] = "void main() {\n";
	const char *const dir = fragment ? "in" : "out";
	const char *const at_main = strstr(src, body);
	const size_t head = (size_t)(at_main - src);
	int at;

	/* the declarations */
	memcpy(buf, src, head);
	buf[head] = 0;
	at = (int)head;
	for (unsigned r = rows; r < 5u; r++) {
		char decl[24];
		char *d;

		snprintf(decl, sizeof(decl), "\n%s vec4 v%u;\n", dir, r);
		d = strstr(buf, decl);
		if (d)
			memset(d + 1, ' ', strlen(dir));
	}
	for (unsigned r = 5; r < rows; r++) {
		char decl[24];

		snprintf(decl, sizeof(decl), "%s vec4 v%u;\n", dir, r);
		at = vfc_cat(buf, at, decl);
	}
	at = vfc_cat(buf, at, body);
	for (unsigned r = rows; fragment && r < 5u; r++) {
		char line[32];

		snprintf(line, sizeof(line), "    v%u = v%u.yzwx;\n", r, r % rows);
		at = vfc_cat(buf, at, line);
	}
	/* main()'s text without its closing brace, the last two characters */
	at = vfc_cat(buf, at, at_main + sizeof(body) - 1u);
	if (at >= (int)VFC_SRC)
		return; /* cut off: it does not compile, and the sweep says so */
	at -= 2;
	buf[at] = 0;
	for (unsigned r = rows; !fragment && r < 5u; r++) {
		char line[32];

		snprintf(line, sizeof(line), "    v0 += v%u;\n", r);
		at = vfc_cat(buf, at, line);
	}
	for (unsigned r = 5; r < rows; r++) {
		char line[32];

		snprintf(line, sizeof(line), fragment ? "    o += 0.01 * v%u;\n" : "    v%u = v%u.wzyx;\n", r, r - 5u);
		at = vfc_cat(buf, at, line);
	}
	(void)vfc_cat(buf, at, "}\n");
}

/* the large draw's program of a sweep; 0 when it failed */
static GLuint vfc_sweep_program(const struct vfc_sweep *s)
{
	static char fs[VFC_SRC];
	char name[32];

	(void)vfc_cat(fs, vfc_cat(fs, 0, vfc_terrain_head[1]), vfc_terrain_fs);
	vfc_with_rows(vfc_fsrc, fs, true, s->rows);
	if (s->vs == VFC_VS_TERRAINVTF)
		vfc_with_rows(vfc_vsrc, vfc_terrain_vtf_vs, false, s->rows);
	else
		vfc_make_vs(s->vs, s->rows);
	snprintf(name, sizeof(name), "ring %s o%u", vfc_vs_name[s->vs], s->rows + 1u);
	return vfc_sized_program(name, vfc_vsrc);
}

/* prog in use, reading the list's vertices from vb */
static void vfc_sweep_use(GLuint prog, GLuint vb)
{
	const GLint xy = glGetAttribLocation(prog, "a_xy"), aux = glGetAttribLocation(prog, "a_aux");

	glUseProgram(prog);
	for (unsigned j = 0; j < 8u; j++)
		glDisableVertexAttribArray(j);
	glBindBuffer(GL_ARRAY_BUFFER, vb);
	glVertexAttribPointer((GLuint)xy, 2, GL_FLOAT, GL_FALSE, sizeof(struct vfc_vtx), (const void *)0);
	glEnableVertexAttribArray((GLuint)xy);
	if (aux >= 0) {
		glVertexAttribIPointer((GLuint)aux, 2, GL_SHORT, sizeof(struct vfc_vtx), (const void *)8);
		glEnableVertexAttribArray((GLuint)aux);
	}
	glBindBuffer(GL_ARRAY_BUFFER, 0);
}

/* The sweeps (the head of this file), into the bound target with depth; m takes
 * its pixels to clip space, vb holds the list, nq its cells. */
static bool vfc_ring(GLuint vb, uint32_t nq, const float *m)
{
	const GLuint pad = link_program(vfc_pad_vs, vfc_pad_fs);
	uint32_t sum = 0; /* vertices x outputs of every draw so far */
	bool ok = pad != 0;

	if (!ok)
		pr_err("gl_test: vsfscost ring: the padding program did not link\n");
	else {
		glUseProgram(pad);
		glUniformMatrix4fv(glGetUniformLocation(pad, "u_m"), 1, GL_FALSE, m);
	}
	for (unsigned i = 0; ok && i < sizeof(vfc_sweeps) / sizeof(vfc_sweeps[0]); i++) {
		const struct vfc_sweep *s = &vfc_sweeps[i];
		const unsigned outs = s->rows + 1u;
		const GLuint prog = vfc_sweep_program(s);

		if (!prog) {
			pr_err("gl_test: vsfscost ring %s o%u: did not link\n", vfc_vs_name[s->vs], outs);
			ok = false;
			break;
		}
		glUseProgram(prog);
		glUniformMatrix4fv(glGetUniformLocation(prog, "u_m"), 1, GL_FALSE, m);
		glUniform1i(glGetUniformLocation(prog, "u_height"), 1);
		glUniform1i(glGetUniformLocation(prog, "u_bump"), 2);
		glUniform1f(glGetUniformLocation(prog, "u_z"), 0.0f);
		glUniform4f(glGetUniformLocation(prog, "u_a"), 0.3f, 0.5f, 0.7f, 0.9f);
		glUniform4f(glGetUniformLocation(prog, "u_b"), 0.2f, 0.4f, 0.6f, 0.8f);

		vfc_clear_before(VFC_LIST);
		vfc_sweep_use(prog, vb);
		vfc_draw(VFC_LIST, nq); /* warm-up */
		glFinish();
		sum += nq * 6u * outs;
		for (unsigned p = 0; ok && p < VFC_PASSES; p++) {
			uint32_t at[VFC_POS], us[VFC_POS], rd[VFC_POS];

			/* now_ms() is the uptime, as the lifetime is */
			if (now_ms() / 1000u + VFC_PASS_S > CONFIG_YAKOGL_STM32MP2_LIFETIME_S) {
				pr_err("gl_test: vsfscost ring %s o%u pad%u: pass %u not started, the board's lifetime "
				       "(%u s) is near\n",
				       vfc_vs_name[s->vs], outs, s->pad, p, (unsigned)CONFIG_YAKOGL_STM32MP2_LIFETIME_S);
				ok = false;
				break;
			}
			for (unsigned n = 0; n < VFC_POS; n++) {
				struct gc_render_perf p0, p1;

				vfc_clear_before(VFC_LIST);
				vfc_sweep_use(pad, vb);
				glDrawArrays(GL_POINTS, 0, s->pad);
				glFinish();
				sum += s->pad; /* one output */
				at[n] = sum % VFC_POS;
				vfc_sweep_use(prog, vb);
				gc_render_perf(&p0);
				vfc_draw(VFC_LIST, nq);
				glFinish();
				gc_render_perf(&p1);
				sum += nq * 6u * outs;
				us[n] = (uint32_t)((p1.gpu_busy_ns - p0.gpu_busy_ns) / 1000u);
				rd[n] = (p1.hi_read_bytes8 - p0.hi_read_bytes8) * GC_HI_COUNT_BYTES;
			}
			for (unsigned n = 0; n < VFC_POS; n++)
				pr_info("gl_test: vsfscost ring %s o%u pad%u: pass %u draw %u: sum %u, busy %u us, rd %u B\n",
					vfc_vs_name[s->vs], outs, s->pad, p, n, at[n], us[n], rd[n]);
		}
		glUseProgram(0);
		glDeleteProgram(prog);
		if (!check_gl_error("vsfscost ring"))
			ok = false;
	}
	glUseProgram(0);
	if (pad)
		glDeleteProgram(pad);
	return ok;
}
#endif

static void vfc_quad(struct vfc_vtx *v, float x0, float y0, float x1, float y1, uint32_t q)
{
	const float xs[4] = { x0, x1, x0, x1 }, ys[4] = { y0, y0, y1, y1 };

	for (unsigned c = 0; c < 4u; c++) {
		v[c].x = xs[c];
		v[c].y = ys[c];
		v[c].ax = (int16_t)(q * 4u + c);
		v[c].ay = (int16_t)(q >> 3);
	}
}

/* quads of one kind; returns how many, *px the pixels they cover */
static uint32_t vfc_geometry(unsigned sz, uint32_t *px)
{
	const uint32_t cols = VFC_W / VFC_QL;
	uint32_t n = VFC_NQ;

	for (uint32_t q = 0; q < VFC_NQ; q++) {
		const float x = (float)((q % cols) * VFC_QL), y = (float)((q / cols) * 2u);
		struct vfc_vtx *v = &vfc_v[4u * q];

		switch (sz) {
		case VFC_ZERO: vfc_quad(v, x, y + 0.5f, x + VFC_QL, y + 0.5f, q); break;
		case VFC_THIN0: vfc_quad(v, x, y + 0.75f, x + VFC_QL, y + 0.875f, q); break;
		case VFC_THIN1: vfc_quad(v, x, y + 0.4375f, x + VFC_QL, y + 0.5625f, q); break;
		case VFC_WIDE2: vfc_quad(v, x, y, x + VFC_QL, y + 2.0f, q); break;
		default: {
			const uint32_t bc = VFC_W / VFC_BIG;
			const float bx = (float)((q % bc) * VFC_BIG), by = (float)((q / bc % bc) * VFC_BIG);

			vfc_quad(v, bx, by, bx + VFC_BIG, by + VFC_BIG, q);
			break;
		}
		}
	}
	switch (sz) {
	case VFC_ZERO:
	case VFC_THIN0: *px = 0; break;
	case VFC_THIN1: *px = VFC_NQ * VFC_QL; break;
	case VFC_WIDE2: *px = VFC_NQ * VFC_QL * 2u; break;
	default:
		n = VFC_NQ * VFC_QL * 2u / (VFC_BIG * VFC_BIG);
		*px = n * VFC_BIG * VFC_BIG;
		break;
	}
	return n;
}

struct vfc_arm {
	uint8_t vs, rows, k, sz;
};

/* the PE, SH and RA signals of each repetition (MC_PROFILE_CONFIG0/1) */
static const struct {
	const char *pe, *sh, *ra;
	uint32_t config0, config1;
} vfc_sig[VFC_REPS] = {
	{ "pe_drawn", "sh_px", "ra_px",
	  VIVS_MC_PROFILE_CONFIG0_PE_PIXEL_COUNT_DRAWN_BY_COLOR_PIPE | VIVS_MC_PROFILE_CONFIG0_SH_RENDERED_PIXEL_COUNTER,
	  VIVS_MC_PROFILE_CONFIG1_RA_VALID_PIXEL_COUNT },
	{ "pe_killed", "sh_ps_inst", "ra_quads",
	  VIVS_MC_PROFILE_CONFIG0_PE_PIXEL_COUNT_KILLED_BY_COLOR_PIPE | VIVS_MC_PROFILE_CONFIG0_SH_PS_INST_COUNTER,
	  VIVS_MC_PROFILE_CONFIG1_RA_TOTAL_QUAD_COUNT },
	{ "pe_depth", "sh_vs_inst", "ra_prims",
	  VIVS_MC_PROFILE_CONFIG0_PE_PIXEL_COUNT_DRAWN_BY_DEPTH_PIPE | VIVS_MC_PROFILE_CONFIG0_SH_VS_INST_COUNTER,
	  VIVS_MC_PROFILE_CONFIG1_RA_TOTAL_PRIMITIVE_COUNT },
};

static int case_vsfscost(void)
{
	/* pixels -> clip over the 512x512 target */
	static const float m[16] = {
		2.0f / VFC_W, 0, 0, 0, 0, 2.0f / VFC_W, 0, 0, 0, 0, 1, 0, -1, -1, 0, 1,
	};
	static GLuint prog[VFC_VS_ALL][4][VFC_NK];
	static struct vfc_arm arms[96];
	GLuint tex = 0, fbo = 0, ib = 0, grid_ib = 0, vb[VFC_SZ_ALL] = { 0 }, ubo[2] = { 0 };
	uint32_t nq[VFC_SZ_ALL], px[VFC_SZ_ALL];
#if VFC_TERRAIN
	GLuint layers = 0;
#endif
#if VFC_LISTARM
	/* the non-indexed arm's target and the textures of its vertex program */
	static const float list_m[16] = {
		2.0f / VFC_LTW, 0, 0, 0, 0, 2.0f / VFC_LTH, 0, 0, 0, 0, 1, 0, -1, -1, 0, 1,
	};
	GLuint list_fbo = 0, list_color = 0, list_depth = 0, list_maps[2] = { 0, 0 };
#endif
	unsigned narms = 0;
	bool ok = true;
#if VSFSCOST_NXP_WINDOW
	/* the knob's mode as found, put back at the end */
	const int mode_was = gc_debug_set_loop_hang(0);
#endif

	free_all_objects();
	memset(prog, 0, sizeof(prog));

#ifndef CONFIG_GL_TEST_MP2_VSFS_TERRAIN
	/* the grid: A, both main vertex shaders x K x every quad, no varyings;
	 * B, 7 varyings; C, the chain vertex shaders */
	for (unsigned vs = VFC_VS_T; vs <= VFC_VS_L; vs++)
		for (unsigned k = 0; k < VFC_NK; k++)
			for (unsigned sz = 0; sz < VFC_SZ_COUNT; sz++)
				arms[narms++] = (struct vfc_arm){ (uint8_t)vs, 0, (uint8_t)k, (uint8_t)sz };
	for (unsigned vs = VFC_VS_T; vs <= VFC_VS_L; vs++)
		for (unsigned k = 0; k < VFC_NK; k += 2u)
			for (unsigned sz = VFC_ZERO; sz <= VFC_WIDE2; sz += VFC_WIDE2)
				arms[narms++] = (struct vfc_arm){ (uint8_t)vs, 7, (uint8_t)k, (uint8_t)sz };
	/* the output count alone: 1 and 3 varyings; the long chain with 7 */
	for (unsigned vs = VFC_VS_T; vs <= VFC_VS_L; vs++)
		for (unsigned rows = 1; rows <= 3u; rows += 2u)
			arms[narms++] = (struct vfc_arm){ (uint8_t)vs, (uint8_t)rows, 0, VFC_ZERO };
	arms[narms++] = (struct vfc_arm){ VFC_VS_C40, 7, 0, VFC_ZERO };
	arms[narms++] = (struct vfc_arm){ VFC_VS_C40, 7, 2, VFC_WIDE2 };
	for (unsigned vs = VFC_VS_C10; vs <= VFC_VS_C40; vs++)
		for (unsigned k = 0; k < VFC_NK; k++)
			if (k != 1u)
				for (unsigned sz = VFC_ZERO; sz <= VFC_WIDE2; sz += VFC_WIDE2)
					arms[narms++] = (struct vfc_arm){ (uint8_t)vs, 0, (uint8_t)k, (uint8_t)sz };
#endif
#if VFC_TERRAIN
	for (unsigned vs = VFC_VS_TERRAIN; vs <= VFC_VS_TERRAINTEX; vs++)
		arms[narms++] = (struct vfc_arm){ (uint8_t)vs, 5, 0, VFC_GRID };
#endif
#if VFC_LISTARM
	arms[narms++] = (struct vfc_arm){ VFC_VS_TERRAINVTF, 5, 0, VFC_LIST }; /* the last */
#endif

	/* geometry: one vertex buffer per quad kind, one index buffer */
	for (uint32_t q = 0; q < VFC_NQ; q++) {
		static const uint8_t k6[6] = { 0, 1, 2, 1, 3, 2 };

		for (unsigned c = 0; c < 6u; c++)
			vfc_i[6u * q + c] = (uint16_t)(4u * q + k6[c]);
	}
	glGenBuffers(1, &ib);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ib);
	glBufferData(GL_ELEMENT_ARRAY_BUFFER, sizeof(vfc_i), vfc_i, GL_STATIC_DRAW);
	glGenBuffers(VFC_SZ_ALL, vb);
	for (unsigned sz = 0; sz < VFC_SZ_COUNT; sz++) {
		nq[sz] = vfc_geometry(sz, &px[sz]);
		glBindBuffer(GL_ARRAY_BUFFER, vb[sz]);
		glBufferData(GL_ARRAY_BUFFER, (GLsizeiptr)(nq[sz] * 4u * sizeof(struct vfc_vtx)), vfc_v, GL_STATIC_DRAW);
	}
	glBindBuffer(GL_ARRAY_BUFFER, 0);
#if VFC_TERRAIN
	glGenBuffers(1, &grid_ib);
	nq[VFC_GRID] = VFC_NQ;
	vfc_terrain_geometry(vb[VFC_GRID], grid_ib, &px[VFC_GRID]);
#endif
#if VFC_LISTARM
	nq[VFC_LIST] = VFC_LW * VFC_LH;
	vfc_list_geometry(vb[VFC_LIST], &px[VFC_LIST]);
#endif

	/* the line shader's blocks: every mask bit set, block size 4, the
	 * offsets 0..4, so every property is read */
	{
		static const uint32_t header[12] = { 0x1fu, 0, 4u, 0, 1u, 2u, 3u, 4u, 1u, 0, 0, 0 };
		static float props[64 * 4];

		for (unsigned i = 0; i < 64u * 4u; i++)
			props[i] = (float)(i * 37u % 1000u);
		glGenBuffers(2, ubo);
		glBindBuffer(GL_UNIFORM_BUFFER, ubo[0]);
		glBufferData(GL_UNIFORM_BUFFER, sizeof(header), header, GL_STATIC_DRAW);
		glBindBuffer(GL_UNIFORM_BUFFER, ubo[1]);
		glBufferData(GL_UNIFORM_BUFFER, sizeof(props), props, GL_STATIC_DRAW);
		glBindBuffer(GL_UNIFORM_BUFFER, 0);
		glBindBufferBase(GL_UNIFORM_BUFFER, 0, ubo[0]);
		glBindBufferBase(GL_UNIFORM_BUFFER, 1, ubo[1]);
	}

	glGenTextures(1, &tex);
	glBindTexture(GL_TEXTURE_2D, tex);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, VFC_W, VFC_W, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glBindTexture(GL_TEXTURE_2D, 0);
	glGenFramebuffers(1, &fbo);
	glBindFramebuffer(GL_FRAMEBUFFER, fbo);
	glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
	if (glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE) {
		pr_err("gl_test: vsfscost: the target is not complete\n");
		ok = false;
		goto out;
	}
	glViewport(0, 0, VFC_W, VFC_W);
	glDisable(GL_DEPTH_TEST);
	glDisable(GL_STENCIL_TEST);
	glDisable(GL_CULL_FACE);
	glDisable(GL_BLEND);
	glClearColor(0, 0, 0, 1);
	glClear(GL_COLOR_BUFFER_BIT);
#if VFC_TERRAIN
	glGenTextures(1, &layers);
	vfc_terrain_texture(layers);
#endif
#if VFC_LISTARM
	glGenTextures(2, list_maps);
	vfc_list_textures(list_maps);
	glGenTextures(1, &list_color);
	glActiveTexture(GL_TEXTURE3); /* unit 0 keeps the layers */
	glBindTexture(GL_TEXTURE_2D, list_color);
	glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, VFC_LTW, VFC_LTH, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
	glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
	glBindTexture(GL_TEXTURE_2D, 0);
	glActiveTexture(GL_TEXTURE0);
	glGenRenderbuffers(1, &list_depth);
	glBindRenderbuffer(GL_RENDERBUFFER, list_depth);
	glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH_COMPONENT16, VFC_LTW, VFC_LTH);
	glBindRenderbuffer(GL_RENDERBUFFER, 0);
	glGenFramebuffers(1, &list_fbo);
	glBindFramebuffer(GL_FRAMEBUFFER, list_fbo);
	glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, list_color, 0);
	glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, list_depth);
	if (glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE) {
		pr_err("gl_test: vsfscost: the target with depth is not complete\n");
		ok = false;
		goto out;
	}
	glBindFramebuffer(GL_FRAMEBUFFER, fbo);
#endif
	glFinish();
	if (!check_gl_error("vsfscost setup")) {
		ok = false;
		goto out;
	}
	pr_info("gl_test: vsfscost: %u arms, %u quads a draw, target %ux%u RGBA8 texture\n", narms, VFC_NQ, VFC_W,
		VFC_W);
#if VFC_LISTARM
	pr_info("gl_test: vsfscost terrainvtf: %u vertices without indices, target %ux%u RGBA8 texture with depth16\n",
		VFC_LW * VFC_LH * 6u, VFC_LTW, VFC_LTH);
#endif
#if VFC_RING
	glBindFramebuffer(GL_FRAMEBUFFER, list_fbo);
	glViewport(0, 0, VFC_LTW, VFC_LTH);
	glEnable(GL_DEPTH_TEST);
	if (!vfc_ring(vb[VFC_LIST], nq[VFC_LIST], list_m))
		ok = false;
	glDisable(GL_DEPTH_TEST);
	glBindFramebuffer(GL_FRAMEBUFFER, fbo);
	glViewport(0, 0, VFC_W, VFC_W);
#endif

	/* with VSFSCOST_NXP_WINDOW each arm comes twice in a row, once a word set */
	for (unsigned run = 0; run < narms * VFC_NWORDS; run++) {
		const unsigned ai = run / VFC_NWORDS;
		const struct vfc_arm *a = &arms[ai];
		const unsigned ri = a->rows >= 5u ? 3u : a->rows == 3u ? 2u : a->rows;
		GLuint *pp = &prog[a->vs][ri][a->k];
		uint64_t busy_min = UINT64_MAX;
		uint32_t cyc_min = UINT32_MAX, rd_at_min = 0, wall_min = UINT32_MAX;
		uint32_t pe[VFC_REPS], sh[VFC_REPS], ra[VFC_REPS];
		GLint loc;
		unsigned reps = VFC_REPS;
#if VFC_LISTARM
		uint32_t draw_us[VFC_DRAWS], draw_rd[VFC_DRAWS];

		if (a->sz >= VFC_GRID)
			reps = VFC_DRAWS;
#endif

		if (!*pp) {
#if VFC_TERRAIN
			if (a->sz >= VFC_GRID) {
				*pp = vfc_terrain_program(a->vs);
			} else
#endif
			{
				vfc_make_vs(a->vs, a->rows);
				vfc_make_fs(vfc_ks[a->k], a->rows);
				*pp = link_program(vfc_vsrc, vfc_fsrc);
			}
			if (!*pp) {
				pr_err("gl_test: vsfscost %s r%u k%u: did not link\n", vfc_vs_name[a->vs], a->rows,
				       vfc_ks[a->k]);
				ok = false;
				continue;
			}
			glUseProgram(*pp);
			glUniformMatrix4fv(glGetUniformLocation(*pp, "u_m"), 1, GL_FALSE, m);
#if VFC_LISTARM
			if (a->sz == VFC_LIST) {
				glUniformMatrix4fv(glGetUniformLocation(*pp, "u_m"), 1, GL_FALSE, list_m);
				glUniform1i(glGetUniformLocation(*pp, "u_height"), 1);
				glUniform1i(glGetUniformLocation(*pp, "u_bump"), 2);
			}
#endif
			glUniform1f(glGetUniformLocation(*pp, "u_z"), 0.0f);
			glUniform4f(glGetUniformLocation(*pp, "u_b"), 0.2f, 0.4f, 0.6f, 0.8f);
			if (a->vs != VFC_VS_L) {
				glUniform4f(glGetUniformLocation(*pp, "u_a"), 0.3f, 0.5f, 0.7f, 0.9f);
			} else {
				glUniform4f(glGetUniformLocation(*pp, "u_fallback"), 0.1f, 0.2f, 0.3f, 0.4f);
				glUniformBlockBinding(*pp, glGetUniformBlockIndex(*pp, "Header"), 0);
				glUniformBlockBinding(*pp, glGetUniformBlockIndex(*pp, "Props"), 1);
			}
		}
		glUseProgram(*pp);
		for (unsigned j = 0; j < 8u; j++)
			glDisableVertexAttribArray(j);
		glBindBuffer(GL_ARRAY_BUFFER, vb[a->sz]);
		loc = glGetAttribLocation(*pp, "a_xy");
		glVertexAttribPointer((GLuint)loc, 2, GL_FLOAT, GL_FALSE, sizeof(struct vfc_vtx), (const void *)0);
		glEnableVertexAttribArray((GLuint)loc);
		loc = glGetAttribLocation(*pp, "a_aux");
		glVertexAttribIPointer((GLuint)loc, 2, GL_SHORT, sizeof(struct vfc_vtx), (const void *)8);
		glEnableVertexAttribArray((GLuint)loc);
		glBindBuffer(GL_ARRAY_BUFFER, 0);
		glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, a->sz == VFC_GRID ? grid_ib : ib);

#if VSFSCOST_NXP_WINDOW
		gc_debug_set_loop_hang(vfc_words[run % VFC_NWORDS].mode);
#endif
#if VFC_LISTARM
		if (a->sz == VFC_LIST) {
			glBindFramebuffer(GL_FRAMEBUFFER, list_fbo);
			glViewport(0, 0, VFC_LTW, VFC_LTH);
			glEnable(GL_DEPTH_TEST);
		}
#endif
		vfc_clear_before(a->sz);
		vfc_draw(a->sz, nq[a->sz]); /* warm-up */
		glFinish();
		for (unsigned r = 0; r < reps; r++) {
			struct gc_render_perf p0, p1;
			uint32_t t0, wall, cyc;
			uint64_t busy;

			vfc_clear_before(a->sz);
			gc_render_perf_select(vfc_sig[r % VFC_REPS].config0, vfc_sig[r % VFC_REPS].config1);
			gc_render_perf(&p0);
			t0 = now_ms();
			vfc_draw(a->sz, nq[a->sz]);
			glFinish();
			wall = now_ms() - t0;
			gc_render_perf(&p1);
			busy = p1.gpu_busy_ns - p0.gpu_busy_ns;
			cyc = (p1.hi_total_cycles - p0.hi_total_cycles) - (p1.hi_idle_cycles - p0.hi_idle_cycles);
			if (r < VFC_REPS) {
				pe[r] = p1.mc_pe - p0.mc_pe;
				sh[r] = p1.mc_sh - p0.mc_sh;
				ra[r] = p1.mc_ra - p0.mc_ra;
			}
#if VFC_LISTARM
			if (a->sz >= VFC_GRID) {
				draw_us[r] = (uint32_t)(busy / 1000u);
				draw_rd[r] = (p1.hi_read_bytes8 - p0.hi_read_bytes8) * GC_HI_COUNT_BYTES;
			}
#endif
			if (busy < busy_min) {
				busy_min = busy;
				cyc_min = cyc;
				rd_at_min = (p1.hi_read_bytes8 - p0.hi_read_bytes8) * GC_HI_COUNT_BYTES;
			}
			if (wall < wall_min)
				wall_min = wall;
		}
#if VFC_LISTARM
		/* printed after the draws, so that they come in a row */
		for (unsigned r = 0; a->sz >= VFC_GRID && r < reps; r++)
			pr_info(VFC_LINE "%s r%u k%u %s: draw %u: busy %u us, rd %u B\n",
				VFC_WORDS vfc_vs_name[a->vs], a->rows, vfc_ks[a->k], vfc_sz_name[a->sz], r, draw_us[r],
				draw_rd[r]);
#endif
		{
			const uint32_t tris = nq[a->sz] * 2u;
			/* hundredths of a ns a triangle */
			const uint32_t ns_c = (uint32_t)(busy_min * 100u / tris);

			pr_info(VFC_LINE "%s r%u k%u %s: %u tris, %u px, busy %u us min, %u.%02u ns/tri, "
				"%u cyc, wall %u ms, rd %u B\n",
				VFC_WORDS vfc_vs_name[a->vs], a->rows, vfc_ks[a->k], vfc_sz_name[a->sz], tris, px[a->sz],
				(uint32_t)(busy_min / 1000u), ns_c / 100u, ns_c % 100u, cyc_min, wall_min, rd_at_min);
			/* the counters depend on the quad kind alone: printed with
			 * the first arm of each */
			if (ai < VFC_SZ_COUNT || a->sz >= VFC_GRID)
				pr_info(VFC_LINE "%s r%u k%u %s: %s %u %s %u %s %u | %s %u %s %u %s %u | "
					"%s %u %s %u %s %u\n",
					VFC_WORDS vfc_vs_name[a->vs], a->rows, vfc_ks[a->k], vfc_sz_name[a->sz], vfc_sig[0].pe,
					pe[0], vfc_sig[0].sh, sh[0], vfc_sig[0].ra, ra[0], vfc_sig[1].pe, pe[1],
					vfc_sig[1].sh, sh[1], vfc_sig[1].ra, ra[1], vfc_sig[2].pe, pe[2], vfc_sig[2].sh,
					sh[2], vfc_sig[2].ra, ra[2]);
		}
		if (!check_gl_error("vsfscost arm"))
			ok = false;
	}
	gc_render_perf_select(0, 0);

out:
#if VSFSCOST_NXP_WINDOW
	gc_debug_set_loop_hang(mode_was);
#endif
	for (unsigned j = 0; j < 8u; j++)
		glDisableVertexAttribArray(j);
	glBindBuffer(GL_ARRAY_BUFFER, 0);
	glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
	glBindBufferBase(GL_UNIFORM_BUFFER, 0, 0);
	glBindBufferBase(GL_UNIFORM_BUFFER, 1, 0);
	glUseProgram(0);
	glBindFramebuffer(GL_FRAMEBUFFER, 0);
	glDeleteFramebuffers(1, &fbo);
	glDeleteTextures(1, &tex);
#if VFC_TERRAIN
	glBindTexture(GL_TEXTURE_2D, 0);
	glDeleteTextures(1, &layers);
#endif
#if VFC_LISTARM
	glDisable(GL_DEPTH_TEST);
	for (unsigned t = 0; t < 2u; t++) {
		glActiveTexture(GL_TEXTURE1 + t);
		glBindTexture(GL_TEXTURE_2D, 0);
	}
	glActiveTexture(GL_TEXTURE0);
	glDeleteTextures(2, list_maps);
	glDeleteTextures(1, &list_color);
	glDeleteRenderbuffers(1, &list_depth);
	glDeleteFramebuffers(1, &list_fbo);
#endif
	glDeleteBuffers(1, &ib);
	glDeleteBuffers(1, &grid_ib);
	glDeleteBuffers(VFC_SZ_ALL, vb);
	glDeleteBuffers(2, ubo);
	for (unsigned vs = 0; vs < VFC_VS_ALL; vs++)
		for (unsigned ri = 0; ri < 4u; ri++)
			for (unsigned k = 0; k < VFC_NK; k++)
				if (prog[vs][ri][k])
					glDeleteProgram(prog[vs][ri][k]);
	return ok && check_gl_error("vsfscost teardown") ? 0 : -1;
}
#else
static int case_vsfscost(void)
{
	return -3; /* skipped by name: the GC7000UL under Zephyr only */
}
#endif
