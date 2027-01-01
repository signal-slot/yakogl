#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Draw once with one GLSL ES 1.00 program through a Mesa GL driver, so the
driver compiles it as an application's draw would (the reference arm of
tools/mali/drm_shim_ref.sh).

    tools/mali/gl_ref.py <libdir> vs.vert fs.frag [--prim triangles|lines|points]
        [--size WxH] [--viewport X,Y,W,H] [--depth-range N,F] [--uniform-values]
        [--second-frame] [--depth-stencil] [--second-clear colour|depth|stencil]
        [--second-clear-scissor X,Y,W,H] [--second-clear-mask R,G,B,A]
        [--second-clear-buffer N]
        [--blend-func SRC,DST[,SRC_A,DST_A]] [--blend-equation MODE[,MODE_A]]
        [--blend-color R,G,B,A] [--mrt N] [--levels N]
        [--samples 4] [--interleaved] [--instances N] [--divisors D0,D1,...]
        [--vertices N] [--first F] [--occlusion-across]
        [--attrib-bindings NAME=LOC,NAME=LOC,...] [--struct-samplers]
        [--depth-func F] [--depth-mask 0|1] [--stencil S] [--stencil-back S]
        [--cull front|back] [--front-face cw|ccw] [--polygon-offset F,U]
        [--scissor X,Y,W,H] [--color-mask R,G,B,A] [--line-width W]
        [--indices u8|u16|u32:I,I,...] [--element-buffer OFFSET] [--occlusion]
        [--target rgb565|xrgb8888|FORMAT[,FORMAT...]] [--no-colour]
        [--constant-attrib NAME=X,Y,Z,W] [--clear-only] [--clear-color R,G,B,A]
        [--tex2d WxH,LEVELS,MIN,MAG,WRAP_S,WRAP_T] [--etc1]
        [--texture TARGET,FORMAT,WxH[xD],LEVELS[,KEY=VALUE...] ...]
        [--cube-filter MIN,MAG,WRAP_S,WRAP_T]

<libdir> holds the libEGL.so.1 and libGLESv2.so.2 to use. The program runs on
an EGL surfaceless display (EGL_PLATFORM_SURFACELESS_MESA) into a WxH RGBA8
framebuffer object (64x64 by default; the viewport is the whole framebuffer
and the depth range 0,1 unless given: a run that sets them makes the
viewport scale and offset words of the trace's FAU table distinct), binds the attributes to locations in declaration order
(unless `--attrib-bindings`; see "Attribute locations" below), gives each a buffer of zeros, clears and draws
six vertices, then glFlush()es: the driver submits the job, and a pandecode
trace (PAN_MESA_DEBUG=trace) holds the programs. It reads nothing back, as it
runs on drm-shim, where no job ever completes. Prints the renderer and
glGetError, and exits non-zero on any EGL or GL failure.

`--uniform-values` sets every float uniform the two stages declare, so the
trace's FAU table names each pushed uniform word by its value: uniform k of
the declaration list (the vertex shader's, then the fragment shader's not
already declared, `uniforms()`) gets component c (column-major for a matrix)
= 16 * (k + 1) + c, an integer fp16 holds exactly. Without it every uniform
is 0 and a uniform word cannot be told from a zero pad. An `int` / `ivecN`
uniform gets the same values as integers, a `bool` / `bvecN` one true where
c is even and false where it is odd (`uniform_components()`), a `uint` /
`uvecN` one the integers with glUniform*uiv.

A uniform of a named struct type (`struct S { ... }; uniform S u;`, or an
array of them, `uniform S u[3];`) is set member by member through the
locations dEQP looks up: `u.m0`, an array member element by element
(`u.m2[0]`, `u.m2[1]`, ...), an array of structs element by element
(`u[0].m0`, ..., `u[1].m0`, ...), a nested struct `u.m1.ms0`, depth first in
declaration order (`uniform_leaves()`). Each such member takes the next
uniform index k, so the uniforms declared after a struct move up by its
member count less one; a program without a struct numbers as before
(`uniform_settings()`). A sampler member is bound to a texture unit, not set (below); a struct defined inline in the uniform declaration. A plain array uniform
(`uniform vec4 u[3];`) stays unset, as before: its location lookup is -1.

The sampler members of a struct uniform are bound like plain samplers, in
structs, arrays of structs and nested structs: each sampler leaf of
`uniform_leaves()` (`u.m0`, `u.m2[1]`, ...) takes the next texture unit at its
declaration's place, and `--uniform-values` skips it. `--struct-samplers` is
accepted and does nothing (it was the opt-in before this was the default).

`--second-frame` draws again after the glFlush, without a clear, and flushes:
the second frame starts from the first one's image, which Mesa reloads
with its preload shader (pan_fb_preload.c), so the trace holds that
program too.

`--samples 4` draws into a WxH pbuffer of a 4x RGB8 config (EGL_SAMPLES 4,
gl_test's 4x config) instead of the framebuffer object: Mesa keeps the
surface's four samples in memory. With `--second-frame` the second frame is
gl_test case 214's split 4x frame (tools/cts/log/2026-10-28-splitref): its
pre-frame draw reloads each sample with Mesa's per-sample preload program,
which the trace then holds. Not with `--mrt` or `--depth-stencil`.

`--depth-stencil` attaches a D24S8 renderbuffer as depth and stencil,
clears both with the colour, and draws with the depth test (LESS, writes
on) and the stencil test (ALWAYS, REPLACE): with `--second-frame` the
second frame also reloads depth and stencil, Mesa's Z/S preload (pre
frame 1). `--second-clear depth` (or `stencil`) clears that plane first
in the second frame, so Mesa preloads only the other one.

`--second-clear colour` (with `--second-frame`) clears the colour first in
the second frame. `--second-clear-scissor X,Y,W,H` makes that clear (any
plane's) a scissored one, GL_SCISSOR_TEST on with that box for the clear
alone, and `--second-clear-mask R,G,B,A` (0 or 1 each) a masked one,
glColorMask for the clear alone: st/mesa draws such a clear as a quad
(`clear_with_quad`, st_cb_clear.c), into the second frame, which then
starts from the first one's image.

`--second-clear-buffer N` (with `--mrt` and `--second-frame`) clears draw
buffer N alone first in the second frame, glClearBufferfv(GL_COLOR, N,
{0.25, 0.5, 0.75, 1.0}): that target starts from its own clear colour and
the others from their old images, so Mesa's preload draws back only those
(`fb->rts[N].preload` off, its blend descriptor off, its render target
cleared to that colour; gl_test case 106's targets starting apart).
The scissor and the mask above hold for this clear too: st/mesa then draws
it, the other targets' writes off.

`--depth-func F` (a GL compare function without `GL_`, e.g. GEQUAL) and
`--depth-mask 0|1` replace the depth test's LESS and its writes, and
`--stencil FUNC,REF,VALUEMASK,FAIL,ZFAIL,ZPASS,WRITEMASK` (GL names without
`GL_`: `ALWAYS,1,255,KEEP,KEEP,REPLACE,255` is the default) the stencil
test's state, both faces with glStencilFunc, glStencilOp and glStencilMask;
`--stencil-back` the same for the back face alone (glStencil*Separate),
after the front. All three need `--depth-stencil` and are set after the
clear, which their write masks would cut.

`--cull front|back` turns GL_CULL_FACE on with that glCullFace, and
`--front-face cw|ccw` sets glFrontFace. `--polygon-offset F,U` turns
GL_POLYGON_OFFSET_FILL on with glPolygonOffset(F, U). `--scissor X,Y,W,H`
turns GL_SCISSOR_TEST on with that box; it does not cut the clear (the
clear comes first). `--color-mask R,G,B,A` (0 or 1 each) sets glColorMask
for the draw, after the clear. `--line-width W` sets glLineWidth.

`--indices u8|u16|u32:I,I,...` draws with glDrawElements from a client array
of those indices (GL_UNSIGNED_BYTE, GL_UNSIGNED_SHORT or GL_UNSIGNED_INT,
OES_element_index_uint) instead of glDrawArrays(…, 0, 6); the attribute
arrays hold six vertices, so no index may exceed 5 (`--vertices` makes them longer). `--element-buffer
OFFSET` puts them in a GL_ELEMENT_ARRAY_BUFFER instead, from byte OFFSET on
(the bytes before it 0xff; OFFSET a multiple of the index size, ES 2.0
2.8), and draws from that offset: the driver reads them in place (Mesa's
index bounds from its per-buffer min/max cache). `--occlusion` counts the draw in a
GL_ANY_SAMPLES_PASSED_EXT query (EXT_occlusion_query_boolean), begun before
the draw and ended after it.

`--no-colour` (with `--depth-stencil`) leaves the colour attachment out:
the framebuffer object has the D24S8 renderbuffer alone (on both
attachments), and the draw writes depth and stencil only, a depth-only
frame (Mesa's framebuffer of no render target, pan_desc.c's `!rt`
branch). Not with `--mrt`, `--samples 4` or `--target`.

`--target rgb565` draws into a GL_RGB565 renderbuffer
(PIPE_FORMAT_B5G6R5_UNORM) instead of the RGBA8 texture; `--target
xrgb8888` into a WxH pbuffer of a one-sample R8G8B8 config with no alpha
(the surfaceless platform's XRGB8888 visual, PIPE_FORMAT_B8G8R8X8_UNORM,
which Mesa draws upside down, as a window system surface), the default
framebuffer. Neither with `--mrt`, `--samples 4`; xrgb8888 not with
`--depth-stencil`.

`--target FORMAT` with an ES 3.0 sized format's name in lower case
(`ES3_TARGETS`: srgb8_alpha8, rgb10_a2, r8, rg8, the half floats and the
integer formats) draws into a texture of that format, in an ES 3 context;
the shaders may still be GLSL ES 1.00. `--target F0,F1,...` attaches one
texture a format (rgba8 is one of them) and draws into them all, as
`--mrt` does into RGBA8 ones; `none` in the list leaves that attachment
out and its draw buffer GL_NONE. An integer target is cleared with
glClearBufferiv / glClearBufferuiv, to `INT_CLEAR` / `UINT_CLEAR`, where
glClear is undefined; so is it by `--second-clear colour`, and by
`--second-clear-buffer N`, which clears it alone.

`--clear-color R,G,B,A` replaces glClearColor's 0,0,1,1 (whose sRGB
encoding is itself).

`--constant-attrib NAME=X,Y,Z,W` leaves attribute NAME's array disabled
and sets its current value with glVertexAttrib4f (ES 2.0 path, not with
`--interleaved`): the driver reads it as a constant.

`--tex2d WxH,LEVELS,MIN,MAG,WRAP_S,WRAP_T` (ES 2.0 path) replaces every
plain sampler2D's 2x2 texture: a WxH RGBA8 texture of LEVELS levels, each
given with glTexImage2D (level l `max(W >> l, 1)` x `max(H >> l, 1)`),
the GL filter and wrap names without `GL_` (e.g.
`8x8,4,LINEAR_MIPMAP_NEAREST,LINEAR,REPEAT,MIRRORED_REPEAT`).

`--texture TARGET,FORMAT,WxH[xD],LEVELS[,KEY=VALUE...]`, once a sampler,
gives the n-th sampler (of any type) this texture in place of its own: TARGET
2d, cube, 3d or array, FORMAT a name of TEXTURE_FORMATS (ES 3.0 internal
formats), LEVELS levels of zero texels given one by one, then the state its
keys name (GL's defaults otherwise): min, mag, s, t, r (filters and wraps),
base, max, minlod, maxlod, swizzle=BGR1 (what R, G, B, A read), func=LESS (a
depth texture compared by that function).

`--etc1` (ES 2.0 path, with GL_OES_compressed_ETC1_RGB8_texture) makes the
textures GL_ETC1_RGB8_OES ones, each level given with glCompressedTexImage2D
(8 bytes a 4x4 block, the blocks' bytes a counter): a plain sampler2D's is
`--tex2d`'s size and levels (the 2x2 one without it), a samplerCube's the
16x16 five-level cube of case 113, every face.

`--cube-filter MIN,MAG,WRAP_S,WRAP_T` (ES 2.0 path) gives every samplerCube's
texture these filters and wraps (`--tex2d`'s names) in place of case 113's
GL_NEAREST_MIPMAP_NEAREST, GL_NEAREST and clamp to edge.

`--clear-only` clears (as every run does) and flushes without drawing: the
frame is the clear alone. With `--second-frame` the second frame draws as
usual (it starts from the cleared image).

`--blend-func SRC,DST` turns GL_BLEND on for the draw with glBlendFunc of
the two GL factor names (without the `GL_` prefix, e.g.
`CONSTANT_COLOR,ONE_MINUS_CONSTANT_COLOR`); four names are
glBlendFuncSeparate's (the colour's two, then the alpha's).
`--blend-equation MODE` (FUNC_ADD, FUNC_SUBTRACT, FUNC_REVERSE_SUBTRACT;
MIN and MAX, EXT_blend_minmax's)
calls glBlendEquation after it, two modes glBlendEquationSeparate. And
`--blend-color` sets glBlendColor (0,0,0,0 by default). A blend the Mali's fixed-function unit
cannot run (two different constants read, MIN/MAX, SRC_ALPHA_SATURATE) is
drawn by the driver with a blend shader, which the trace disassembles after
the draw's blend descriptor ("Blend shader 0 @<va>", then its Shader block).

`--mrt N` makes the context an ES 3.0 one (the shaders are `#version 300 es`,
their inputs `layout(location)`; nothing is bound by name) and the framebuffer
N RGBA8 colour attachments, all enabled with glDrawBuffers, so the program's
outputs `layout(location = i)` each end in a BLEND of render target i and the
trace holds N render target and blend descriptors (gl_test cases 55 and 106).

Each sampler2D or samplerCube uniform (with or without `--uniform-values`)
reads its own texture unit, the n-th sampler of the declaration list unit n:
a 2x2 RGBA8 texture, nearest, clamped to the edge, or for a samplerCube gl_test
case 113's cube (16x16 RGBA8, five levels on each of the six faces,
GL_NEAREST_MIPMAP_NEAREST, clamped to the edge), so the trace holds the cube
texture descriptor and its planes too. A sampler keeps its place in the
numbering of the float uniforms.

Attribute locations: the ones yakogl's link gives the program
(src/gl/program.rs `attrib_layout`; the compiler's own layout when nothing
is bound), so that a reference is what Mesa compiles for the same
glBindAttribLocation calls. Each attribute in declaration order takes the
lowest free run of locations, a matN attribute N consecutive ones, one per
column (OpenGL ES 2.0.25 section 2.10.4), as dEQP and gl_test case 63 draw
it. Every location up to the highest one taken gets a vec4 client array of
zeros and is enabled, a matrix's columns included. There is no option for
another numbering: a draw that bound a matrix to one location aliased the
next attribute with the matrix's second column, a program the product never
links for these calls (#25295).

`--interleaved` (ES 2.0 path) changes the arrays only, as gl_test case 63
draws them: all attributes share one interleaved array buffer of zeros, a
matN attribute's N columns of N floats each (the vec4 position first, then
the columns), stride the vertex's size, each location's offset its place in
the vertex, and only the attributes' own locations enabled. The words do not
depend on it; the trace's attribute and buffer records do
(other_63_matattr, vsattr_matcol).

ES 3 mode: when either shader's first line is `#version 300 es`, the context
is an OpenGL ES 3.0 one (EGL_CONTEXT_CLIENT_VERSION 3), the attributes are
the vertex shader's `in` declarations (declaration order, bound the same way),
and two more sampler types get textures, each at its unit as above:
`sampler3D` a 4x4x5 RGBA8 volume (gl_test case 48, GL_LINEAR, clamped on
r too) and `sampler2DArray` an 8x8x3 RGBA8 array (case 46, GL_NEAREST).
`--levels N` (N > 1) gives both a chain of N levels at 16x16 (3D depth 4,
halving; the array 2 layers) with GL_NEAREST_MIPMAP_NEAREST (case 206). A
program without that first line takes the ES 2.0 path above unchanged.
`usampler2D` / `isampler2D` get a 2x2 RGBA8UI / RGBA8I texture (nearest),
`sampler2DShadow` gl_test case 218's 4x4 DEPTH_COMPONENT32F texture under
GL_COMPARE_REF_TO_TEXTURE, as the case sets it: the first such sampler
GL_LESS and GL_NEAREST, the next ones GL_GEQUAL and GL_LINEAR, and
`--uniform-values` sets `int` / `ivecN` and `bool` / `bvecN` uniforms with
glUniform*iv. An `int` / `ivecN` or `uint` / `uvecN` attribute gets an
integer array (glVertexAttribIPointer of GL_INT or GL_UNSIGNED_INT,
`attribute_integers_es3()`), its trace record an integer format.

`--instances N` draws with glDrawArraysInstanced(…, 0, 6, N) instead of
glDrawArrays. `--divisors D0,D1,...` (ES 3 path, one value per `in` of the
vertex shader, in declaration order) draws the way gl_test cases 47 and 141
do: each `in` takes its declared size (float to vec4, not a matrix) from an
array buffer of zeros, the divisor-0 ones interleaved in one buffer of six
vertices, the others interleaved in a second buffer (stride the sum of their
sizes, each one's offset its place in the record) with ceil(N / D) records
for the smallest D, and glVertexAttribDivisor(location, D) set on each. For
case 141 (`--instances 4 --divisors 0,2,2`) that is `pos` stride 16 in a
96-byte buffer and `offs`, `icol` stride 24 at offsets 0 and 8 in a 48-byte
buffer, the case's first draw. Without either option the draw is unchanged.
With `--indices` the draw is glDrawElementsInstanced of those indices.

`--vertices N` draws N vertices instead of six (without `--indices`), and
`--first F` starts glDrawArrays or glDrawArraysInstanced at vertex F; every
per-vertex array then holds F + N vertices (at least six), so an index may
go up to that.

`--occlusion-across` (with `--second-frame`) is `--occlusion` with one query
around both frames' draws: begun before the first draw and ended after the
second one, the flush and the second frame's clear between them.

`--attrib-bindings NAME=LOC,...` binds the named attributes to the given
locations with glBindAttribLocation before the link, as an application that
sets its own bindings does (dEQP's attribute_location tests). Two names may
take one location (GLSL ES 1.00 lets attributes alias; Mesa links such a
program when at most one of the two is statically used, or both are, as dEQP's
bind_aliasing shaders read them under opposite conditions). Attributes the
list does not name take, in declaration order, the lowest locations no listed
attribute covers (a matN attribute covers N);
a name the vertex shader does not declare stops the run. Every location up to
the highest bound one gets a vec4 array of zeros and is enabled. Without the
option the numbering is unchanged, byte for byte.
"""
import ctypes as C
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "vivante"))
import es100 as u  # noqa: E402

EGL_PLATFORM_SURFACELESS_MESA = 0x31DD
EGL_DEFAULT_DISPLAY = None
EGL_OPENGL_ES_API = 0x30A0
EGL_CONTEXT_CLIENT_VERSION = 0x3098
EGL_NONE = 0x3038
EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_SAMPLES = 0x3033, 0x0001, 0x3031
EGL_RED_SIZE, EGL_GREEN_SIZE, EGL_BLUE_SIZE, EGL_WIDTH, EGL_HEIGHT = 0x3024, 0x3023, 0x3022, 0x3057, 0x3056
EGL_ALPHA_SIZE, EGL_DEPTH_SIZE, EGL_STENCIL_SIZE = 0x3021, 0x3025, 0x3026
GL_RGB565 = 0x8D62
GL_VERTEX_SHADER, GL_FRAGMENT_SHADER = 0x8B31, 0x8B30
GL_COMPILE_STATUS, GL_LINK_STATUS, GL_INFO_LOG_LENGTH = 0x8B81, 0x8B82, 0x8B84
GL_TEXTURE_2D, GL_RGBA, GL_UNSIGNED_BYTE = 0x0DE1, 0x1908, 0x1401
GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_COMPLETE = 0x8D40, 0x8CE0, 0x8CD5
GL_COLOR_BUFFER_BIT, GL_FLOAT, GL_RENDERER = 0x4000, 0x1406, 0x1F01
GL_TEXTURE0, GL_NEAREST, GL_CLAMP_TO_EDGE = 0x84C0, 0x2600, 0x812F
GL_RENDERBUFFER, GL_DEPTH24_STENCIL8_OES = 0x8D41, 0x88F0
GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT = 0x8D00, 0x8D20
GL_DEPTH_BUFFER_BIT, GL_STENCIL_BUFFER_BIT = 0x0100, 0x0400
GL_COLOR = 0x1800
GL_DEPTH_TEST, GL_STENCIL_TEST, GL_LESS, GL_ALWAYS, GL_KEEP, GL_REPLACE = 0x0B71, 0x0B90, 0x0201, 0x0207, 0x1E00, 0x1E01
GL_GEQUAL = 0x0206
GL_BLEND = 0x0BE2
GL_FUNCS = {"NEVER": 0x0200, "LESS": 0x0201, "EQUAL": 0x0202, "LEQUAL": 0x0203, "GREATER": 0x0204,
            "NOTEQUAL": 0x0205, "GEQUAL": 0x0206, "ALWAYS": 0x0207}
GL_STENCIL_OPS = {"KEEP": 0x1E00, "ZERO": 0, "REPLACE": 0x1E01, "INCR": 0x1E02, "DECR": 0x1E03,
                  "INVERT": 0x150A, "INCR_WRAP": 0x8507, "DECR_WRAP": 0x8508}
GL_CULL_FACE, GL_FRONT, GL_BACK, GL_CW, GL_CCW = 0x0B44, 0x0404, 0x0405, 0x0900, 0x0901
GL_POLYGON_OFFSET_FILL, GL_SCISSOR_TEST = 0x8037, 0x0C11
GL_UNSIGNED_SHORT, GL_INT, GL_UNSIGNED_INT = 0x1403, 0x1404, 0x1405
GL_ELEMENT_ARRAY_BUFFER = 0x8893
GL_ANY_SAMPLES_PASSED_EXT = 0x8C2F
BLEND_FACTORS = {
    "ZERO": 0, "ONE": 1, "SRC_COLOR": 0x0300, "ONE_MINUS_SRC_COLOR": 0x0301,
    "SRC_ALPHA": 0x0302, "ONE_MINUS_SRC_ALPHA": 0x0303, "DST_ALPHA": 0x0304,
    "ONE_MINUS_DST_ALPHA": 0x0305, "DST_COLOR": 0x0306, "ONE_MINUS_DST_COLOR": 0x0307,
    "SRC_ALPHA_SATURATE": 0x0308, "CONSTANT_COLOR": 0x8001, "ONE_MINUS_CONSTANT_COLOR": 0x8002,
    "CONSTANT_ALPHA": 0x8003, "ONE_MINUS_CONSTANT_ALPHA": 0x8004,
}
BLEND_EQUATIONS = {"FUNC_ADD": 0x8006, "FUNC_SUBTRACT": 0x800A, "FUNC_REVERSE_SUBTRACT": 0x800B,
                   "MIN": 0x8007, "MAX": 0x8008}
GL_TEXTURE_MIN_FILTER, GL_TEXTURE_MAG_FILTER, GL_TEXTURE_WRAP_S, GL_TEXTURE_WRAP_T = 0x2801, 0x2800, 0x2802, 0x2803
GL_TEXTURE_CUBE_MAP, GL_TEXTURE_CUBE_MAP_POSITIVE_X, GL_NEAREST_MIPMAP_NEAREST = 0x8513, 0x8515, 0x2700
GL_TEXTURE_3D, GL_TEXTURE_2D_ARRAY, GL_RGBA8, GL_LINEAR = 0x806F, 0x8C1A, 0x8058, 0x2601
GL_TEXTURE_WRAP_R, GL_TEXTURE_MAX_LEVEL = 0x8072, 0x813D
GL_ETC1_RGB8_OES = 0x8D64
GL_DEPTH_COMPONENT, GL_DEPTH_COMPONENT32F = 0x1902, 0x8CAC
GL_TEXTURE_COMPARE_MODE, GL_TEXTURE_COMPARE_FUNC, GL_COMPARE_REF_TO_TEXTURE = 0x884C, 0x884D, 0x884E
SAMPLERS = ("sampler2D", "samplerCube", "sampler3D", "sampler2DArray", "usampler2D", "isampler2D",
            "sampler2DShadow", "samplerCubeShadow", "sampler2DArrayShadow", "usampler3D", "isampler3D",
            "usamplerCube", "isamplerCube", "usampler2DArray", "isampler2DArray")
# integer samplers: (internal format, format, type) of a 2x2 texture
# the ES 3.0 colour-renderable formats of `--target` (and the half floats of
# EXT_color_buffer_half_float): name -> (internal format, format, type)
GL_RED, GL_RG, GL_RED_INTEGER, GL_RG_INTEGER, GL_RGBA_INTEGER = 0x1903, 0x8227, 0x8D94, 0x8228, 0x8D99
GL_BYTE, GL_SHORT, GL_INT, GL_HALF_FLOAT, GL_UNSIGNED_INT_2_10_10_10_REV = 0x1400, 0x1402, 0x1404, 0x140B, 0x8368
ES3_TARGETS = {
    "rgba8": (0x8058, GL_RGBA, GL_UNSIGNED_BYTE), "srgb8_alpha8": (0x8C43, GL_RGBA, GL_UNSIGNED_BYTE),
    "rgb10_a2": (0x8059, GL_RGBA, GL_UNSIGNED_INT_2_10_10_10_REV),
    "r8": (0x8229, GL_RED, GL_UNSIGNED_BYTE), "rg8": (0x822B, GL_RG, GL_UNSIGNED_BYTE),
    "r16f": (0x822D, GL_RED, GL_HALF_FLOAT), "rg16f": (0x822F, GL_RG, GL_HALF_FLOAT),
    "rgba16f": (0x881A, GL_RGBA, GL_HALF_FLOAT),
    "r8i": (0x8231, GL_RED_INTEGER, GL_BYTE), "r8ui": (0x8232, GL_RED_INTEGER, GL_UNSIGNED_BYTE),
    "r16i": (0x8233, GL_RED_INTEGER, GL_SHORT), "r16ui": (0x8234, GL_RED_INTEGER, GL_UNSIGNED_SHORT),
    "r32i": (0x8235, GL_RED_INTEGER, GL_INT), "r32ui": (0x8236, GL_RED_INTEGER, GL_UNSIGNED_INT),
    "rg8i": (0x8237, GL_RG_INTEGER, GL_BYTE), "rg8ui": (0x8238, GL_RG_INTEGER, GL_UNSIGNED_BYTE),
    "rg16i": (0x8239, GL_RG_INTEGER, GL_SHORT), "rg16ui": (0x823A, GL_RG_INTEGER, GL_UNSIGNED_SHORT),
    "rg32i": (0x823B, GL_RG_INTEGER, GL_INT), "rg32ui": (0x823C, GL_RG_INTEGER, GL_UNSIGNED_INT),
    "rgba8i": (0x8D8E, GL_RGBA_INTEGER, GL_BYTE), "rgba8ui": (0x8D7C, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE),
    "rgba16i": (0x8D88, GL_RGBA_INTEGER, GL_SHORT), "rgba16ui": (0x8D76, GL_RGBA_INTEGER, GL_UNSIGNED_SHORT),
    "rgba32i": (0x8D82, GL_RGBA_INTEGER, GL_INT), "rgba32ui": (0x8D70, GL_RGBA_INTEGER, GL_UNSIGNED_INT),
    "rgb10_a2ui": (0x906F, GL_RGBA_INTEGER, GL_UNSIGNED_INT_2_10_10_10_REV),
}
# what an integer target is cleared to
INT_CLEAR, UINT_CLEAR = (0x11, -0x22, 0x33, -0x44), (0x11, 0x22, 0x33, 1)


def parse_target(text):
    """`rgb565`, `xrgb8888`, or the list of ES 3.0 formats (`none` for an
    attachment left out)."""
    if text in ("rgb565", "xrgb8888"):
        return text
    names = text.split(",")
    if len(names) > 8 or all(n == "none" for n in names) or any(n != "none" and n not in ES3_TARGETS for n in names):
        raise ValueError(text)
    return names


INT_SAMPLERS = {"usampler2D": (0x8D7C, 0x8D99, 0x1401), "isampler2D": (0x8D8E, 0x8D99, 0x1400)}
GL_TEXTURE_BASE_LEVEL, GL_TEXTURE_MIN_LOD, GL_TEXTURE_MAX_LOD = 0x813C, 0x813A, 0x813B
GL_TEXTURE_SWIZZLE_R = 0x8E42
GL_SWIZZLES = {"R": 0x1903, "G": 0x1904, "B": 0x1905, "A": 0x1906, "0": 0, "1": 1}
GL_TARGETS = {"2d": GL_TEXTURE_2D, "cube": GL_TEXTURE_CUBE_MAP, "3d": GL_TEXTURE_3D, "array": GL_TEXTURE_2D_ARRAY}
# --texture's formats: (internal format, format, type), a block format
# (internal format, bytes a block, None)
_RED, _RG, _RGB = 0x1903, 0x8227, 0x1907
_REDI, _RGI, _RGBAI = 0x8D94, 0x8228, 0x8D99
_B, _UB, _S, _US, _I, _UI, _HF = 0x1400, 0x1401, 0x1402, 0x1403, 0x1404, 0x1405, 0x140B
TEXTURE_FORMATS = {
    "RGBA8": (0x8058, GL_RGBA, _UB), "SRGB8_ALPHA8": (0x8C43, GL_RGBA, _UB),
    "R16F": (0x822D, _RED, _HF), "RGBA16F": (0x881A, GL_RGBA, _HF),
    "R32F": (0x822E, _RED, GL_FLOAT), "RGBA32F": (0x8814, GL_RGBA, GL_FLOAT),
    "R11F_G11F_B10F": (0x8C3A, _RGB, 0x8C3B), "RGB9_E5": (0x8C3D, _RGB, 0x8C3E),
    "RGB10_A2": (0x8059, GL_RGBA, 0x8368), "RGB10_A2UI": (0x906F, _RGBAI, 0x8368),
    "R8_SNORM": (0x8F94, _RED, _B), "RG8_SNORM": (0x8F95, _RG, _B), "RGBA8_SNORM": (0x8F97, GL_RGBA, _B),
    "R8UI": (0x8232, _REDI, _UB), "R8I": (0x8231, _REDI, _B), "RG8UI": (0x8238, _RGI, _UB), "RG8I": (0x8237, _RGI, _B),
    "RGBA8UI": (0x8D7C, _RGBAI, _UB), "RGBA8I": (0x8D8E, _RGBAI, _B),
    "R16UI": (0x8234, _REDI, _US), "R16I": (0x8233, _REDI, _S),
    "RG16UI": (0x823A, _RGI, _US), "RG16I": (0x8239, _RGI, _S),
    "RGBA16UI": (0x8D76, _RGBAI, _US), "RGBA16I": (0x8D88, _RGBAI, _S),
    "R32UI": (0x8236, _REDI, _UI), "R32I": (0x8235, _REDI, _I),
    "RG32UI": (0x823C, _RGI, _UI), "RG32I": (0x823B, _RGI, _I),
    "RGBA32UI": (0x8D70, _RGBAI, _UI), "RGBA32I": (0x8D82, _RGBAI, _I),
    "DEPTH_COMPONENT32F": (0x8CAC, 0x1902, GL_FLOAT), "DEPTH_COMPONENT24": (0x81A6, 0x1902, _UI),
    "RGB8_ETC2": (0x9274, 8, None), "SRGB8_ETC2": (0x9275, 8, None),
    "RGB8_A1_ETC2": (0x9276, 8, None), "RGBA8_ETC2_EAC": (0x9278, 16, None), "SRGB8_ALPHA8_ETC2_EAC": (0x9279, 16, None),
}
PRIMS = {"triangles": 0x0004, "lines": 0x0001, "points": 0x0000}


def attributes(text):
    """The attribute names in declaration order (ES 1.00 `attribute` lines)."""
    names = []
    decl = re.compile(r"^\s*attribute\s+(?:(?:highp|mediump|lowp)\s+)?\w+\s+(.*?)\s*;\s*$", re.S)
    for top, kind, chunk in u.es100_statements(u.strip_comments(text)):
        m = decl.match(chunk) if (top and kind == "stmt") else None
        if m:
            names += [d.strip() for d in m.group(1).split(",")]
    return names


def is_es3(*texts):
    """True when a shader's first non-blank line is `#version 300 es`."""
    for text in texts:
        for line in text.splitlines():
            if line.strip():
                if re.match(r"^\s*#\s*version\s+300\s+es\b", line):
                    return True
                break
    return False


def attributes_es3(text):
    """The `in` names of a GLSL ES 3.00 vertex shader in declaration order."""
    names = []
    decl = re.compile(r"^\s*(?:layout\s*\([^)]*\)\s*)?in\s+(?:(?:highp|mediump|lowp)\s+)?\w+\s+(.*?)\s*;\s*$", re.S)
    for top, kind, chunk in u.es100_statements(u.strip_comments(text)):
        m = decl.match(chunk) if (top and kind == "stmt") else None
        if m:
            names += [d.strip() for d in m.group(1).split(",")]
    return names


IN_COMPONENTS = {"float": 1, "vec2": 2, "vec3": 3, "vec4": 4}


def attribute_sizes_es3(text):
    """Name -> components of the `in` declarations of a GLSL ES 3.00 vertex
    shader (float to vec4; anything else None)."""
    sizes = {}
    decl = re.compile(r"^\s*(?:layout\s*\([^)]*\)\s*)?in\s+(?:(?:highp|mediump|lowp)\s+)?(\w+)\s+(.*?)\s*;\s*$", re.S)
    for top, kind, chunk in u.es100_statements(u.strip_comments(text)):
        m = decl.match(chunk) if (top and kind == "stmt") else None
        if m:
            for d in m.group(2).split(","):
                sizes[d.strip()] = IN_COMPONENTS.get(m.group(1))
    return sizes


def attribute_integers_es3(text):
    """Name -> GL_INT or GL_UNSIGNED_INT of the integer `in` declarations of
    a GLSL ES 3.00 vertex shader."""
    types = {}
    decl = re.compile(r"^\s*(?:layout\s*\([^)]*\)\s*)?in\s+(?:(?:highp|mediump|lowp)\s+)?(\w+)\s+(.*?)\s*;\s*$", re.S)
    for top, kind, chunk in u.es100_statements(u.strip_comments(text)):
        m = decl.match(chunk) if (top and kind == "stmt") else None
        if m and re.match(r"(u?int|[iu]vec[234])$", m.group(1)):
            for d in m.group(2).split(","):
                types[d.strip()] = GL_UNSIGNED_INT if m.group(1)[0] == "u" else GL_INT
    return types


def instance_layout(sizes, divisors, instances):
    """The arrays of a `--divisors` draw: (vertex stride, instance stride,
    instance records, [(buffer, offset) per attribute]), buffer 0 the
    vertices' and 1 the instances', offsets in bytes; sizes and divisors are
    per attribute in location order."""
    places, off = [], [0, 0]
    for n, d in zip(sizes, divisors):
        b = 1 if d else 0
        places.append((b, off[b]))
        off[b] += 4 * n
    per_instance = [d for d in divisors if d]
    records = -(-instances // min(per_instance)) if per_instance else 0
    return off[0], off[1], records, places


def attribute_columns(text):
    """Name -> (locations taken, floats per column) of the vertex shader's
    attributes (ES 1.00 `attribute` lines, ES 3.00 `in` ones): matN is N
    columns of N floats, one location each (OpenGL ES 2.0.25 section
    2.10.4), matCxR is C columns of R (GLSL ES 3.00 section 4.1.6), anything
    else one location of four."""
    mats = {"mat%d" % n: (n, n) for n in (2, 3, 4)}
    mats.update({"mat%dx%d" % (c, r): (c, r) for c in (2, 3, 4) for r in (2, 3, 4)})
    cols = {}
    decl = re.compile(r"^\s*(?:attribute|(?:layout\s*\([^)]*\)\s*)?in)\s+(?:(?:highp|mediump|lowp)\s+)?(\w+)\s+"
                      r"(.*?)\s*;\s*$", re.S)
    for top, kind, chunk in u.es100_statements(u.strip_comments(text)):
        m = decl.match(chunk) if (top and kind == "stmt") else None
        if m:
            for d in m.group(2).split(","):
                cols[d.strip()] = mats.get(m.group(1), (1, 4))
    return cols


INT_UNIFORM_COMPONENTS = {"int": 1, "ivec2": 2, "ivec3": 3, "ivec4": 4,
                          "uint": 1, "uvec2": 2, "uvec3": 3, "uvec4": 4}
BOOL_UNIFORM_COMPONENTS = {"bool": 1, "bvec2": 2, "bvec3": 3, "bvec4": 4}
UNIFORM_COMPONENTS = {"float": 1, "vec2": 2, "vec3": 3, "vec4": 4, "mat2": 4, "mat3": 9, "mat4": 16}
# the matrices of GLSL ES 3.00: matCxR, C columns of R components
UNIFORM_COMPONENTS.update({"mat%dx%d" % (c, r): c * r for c in (2, 3, 4) for r in (2, 3, 4)})


def uniforms(*texts):
    """The (name, type) of every uniform the texts declare, in declaration
    order, each name once (a uniform both stages declare is one GL uniform)."""
    out = []
    decl = re.compile(r"^\s*uniform\s+(?:(?:highp|mediump|lowp)\s+)?(\w+)\s+(.*?)\s*;\s*$", re.S)
    for text in texts:
        for top, kind, chunk in u.es100_statements(u.strip_comments(text)):
            m = decl.match(chunk) if (top and kind == "stmt") else None
            if m:
                for d in m.group(2).split(","):
                    if d.strip() not in [n for n, _ in out]:
                        out.append((d.strip(), m.group(1)))
    return out


def uniform_value(k, c):
    """Component c of uniform k under --uniform-values."""
    return float(16 * (k + 1) + c)


def uniform_components(k, ty):
    """What --uniform-values gives uniform k of type ty: (True, floats) for
    a float, vector or matrix, (False, integers) for an int, ivecN, uint,
    uvecN, bool or bvecN (a bool is true where its component is even, so a bvecN has both
    values), None for a type it does not set."""
    if ty in UNIFORM_COMPONENTS:
        return True, [uniform_value(k, c) for c in range(UNIFORM_COMPONENTS[ty])]
    if ty in INT_UNIFORM_COMPONENTS:
        return False, [int(uniform_value(k, c)) for c in range(INT_UNIFORM_COMPONENTS[ty])]
    if ty in BOOL_UNIFORM_COMPONENTS:
        return False, [1 - c % 2 for c in range(BOOL_UNIFORM_COMPONENTS[ty])]
    return None


STRUCT_DEF = re.compile(r"\bstruct\s+(\w+)\s*\{([^{}]*)\}")
MEMBER_DECL = re.compile(r"^\s*(?:(?:highp|mediump|lowp)\s+)?(\w+)\s+(.*?)\s*$", re.S)
DECLARATOR = re.compile(r"^(\w+)\s*(?:\[\s*([^\]]+?)\s*\])?$")


def struct_types(*texts):
    """Name -> [(member, type, array size or None)] of every named
    `struct Name { ... }` the texts define, members in declaration order (the
    first definition of a name wins; a definition nested in another is not
    read)."""
    out = {}
    for text in texts:
        t = u.strip_comments(text)
        defines = u._scan_defines(t)
        for m in STRUCT_DEF.finditer(t):
            members = []
            for stmt in m.group(2).split(";"):
                if not stmt.strip():
                    continue
                d = MEMBER_DECL.match(stmt)
                if not d:
                    raise SystemExit("gl_ref: struct %s: cannot read member %r" % (m.group(1), stmt.strip()))
                for decl in d.group(2).split(","):
                    n = DECLARATOR.match(decl.strip())
                    if not n:
                        raise SystemExit("gl_ref: struct %s: cannot read member %r" % (m.group(1), decl.strip()))
                    members.append((n.group(1), d.group(1), u._resolve_size(n.group(2), defines)))
            out.setdefault(m.group(1), members)
    return out


def uniform_leaves(decl, ty, structs, defines=None):
    """The (GL name, type) pairs --uniform-values sets for the uniform
    declarator `decl` (`u` or `u[3]`) of type ty: [(decl, ty)] itself when ty
    is not a struct (an array declarator included, as before: its location is
    -1 and it stays 0); for a struct, every member of a basic type in
    declaration order, depth first, by the name dEQP looks it up with:
    `u.m0`, an array member element by element `u.m2[0]`, `u.m2[1]`, ..., an
    array of structs element by element `u[0].m0`, ..., `u[1].m0`, and a
    nested struct `u.m1.ms0`."""
    if ty not in structs:
        return [(decl, ty)]
    m = DECLARATOR.match(decl)
    if not m:
        raise SystemExit("gl_ref: cannot read the uniform declarator %r" % decl)

    def expand(name, ty, size):
        out = []
        for e in [name] if size is None else ["%s[%d]" % (name, i) for i in range(size)]:
            if ty in structs:
                for mname, mty, msize in structs[ty]:
                    out += expand(e + "." + mname, mty, msize)
            else:
                out.append((e, ty))
        return out
    return expand(m.group(1), ty, u._resolve_size(m.group(2), defines or {}))


def sampler_leaves(vs_text, fs_text, struct_samplers=True):
    """The (GL name, type) of every sampler to bind, in unit order: the
    plain sampler uniforms of `uniforms()`; with struct_samplers also the
    sampler leaves of the struct uniforms, each at its declaration's place."""
    structs = struct_types(vs_text, fs_text)
    defines = u._scan_defines(u.strip_comments(vs_text) + "\n" + u.strip_comments(fs_text))
    out = []
    for name, ty in uniforms(vs_text, fs_text):
        if ty in SAMPLERS:
            out.append((name, ty))
        elif struct_samplers:
            out += [(l, t) for l, t in uniform_leaves(name, ty, structs, defines) if t in SAMPLERS]
    return out


def uniform_settings(vs_text, fs_text, struct_samplers=True):
    """What --uniform-values sets, in order: (GL name, type, floats, values),
    floats False for glUniform*iv. Value index k counts the uniforms of
    `uniforms()` in declaration order, each sampler keeping its place, and
    each member a struct uniform expands to (`uniform_leaves()`) taking the
    next k: a program without a struct numbers as `enumerate(uniforms())`.
    Stops on a type it does not set (a sampler struct member too, when struct_samplers is False)."""
    structs = struct_types(vs_text, fs_text)
    defines = u._scan_defines(u.strip_comments(vs_text) + "\n" + u.strip_comments(fs_text))
    out, k = [], 0
    for name, ty in uniforms(vs_text, fs_text):
        if ty in SAMPLERS:
            k += 1
            continue
        for leaf, lty in uniform_leaves(name, ty, structs, defines):
            if struct_samplers and lty in SAMPLERS:
                k += 1
                continue
            given = None if lty in SAMPLERS else uniform_components(k, lty)
            if given is None:
                raise SystemExit("gl_ref: --uniform-values does not set a %s uniform (%s)" % (lty, leaf))
            out.append((leaf, lty) + given)
            k += 1
    return out


GL_FILTERS = {"NEAREST": 0x2600, "LINEAR": 0x2601, "NEAREST_MIPMAP_NEAREST": 0x2700,
              "LINEAR_MIPMAP_NEAREST": 0x2701, "NEAREST_MIPMAP_LINEAR": 0x2702, "LINEAR_MIPMAP_LINEAR": 0x2703}
GL_WRAPS = {"REPEAT": 0x2901, "CLAMP_TO_EDGE": 0x812F, "MIRRORED_REPEAT": 0x8370}


def parse_tex2d(text):
    """`WxH,LEVELS,MIN,MAG,WRAP_S,WRAP_T` -> ((W, H), LEVELS, min, mag, (wrap s, wrap t))."""
    size, levels, mn, mg, ws, wt = text.split(",")
    w, h = (int(x) for x in size.split("x"))
    levels = int(levels)
    if w < 1 or h < 1 or not 1 <= levels <= 1 + max(w, h).bit_length() - 1 or GL_FILTERS[mg] > 0x2601:
        raise ValueError(text)
    return (w, h), levels, GL_FILTERS[mn], GL_FILTERS[mg], (GL_WRAPS[ws], GL_WRAPS[wt])


def parse_texture(text):
    """`TARGET,FORMAT,WxH[xD],LEVELS[,KEY=VALUE...]` -> what one --texture says:
    (target, (internal format, format, type or None for blocks), size,
    levels, [(pname, value), ...], [(pname, float), ...])."""
    target, fmt, size, levels, *state = text.split(",")
    size = tuple(int(x) for x in size.split("x"))
    layered = target in ("3d", "array")
    if len(size) != (3 if layered else 2):
        raise ValueError(text)
    ints, floats = {}, []
    for item in state:
        k, _, v = item.partition("=")
        if k in ("min", "mag"):
            ints[{"min": GL_TEXTURE_MIN_FILTER, "mag": GL_TEXTURE_MAG_FILTER}[k]] = GL_FILTERS[v]
        elif k in ("s", "t", "r"):
            ints[{"s": GL_TEXTURE_WRAP_S, "t": GL_TEXTURE_WRAP_T, "r": GL_TEXTURE_WRAP_R}[k]] = GL_WRAPS[v]
        elif k in ("base", "max"):
            ints[{"base": GL_TEXTURE_BASE_LEVEL, "max": GL_TEXTURE_MAX_LEVEL}[k]] = int(v)
        elif k in ("minlod", "maxlod"):
            floats.append(({"minlod": GL_TEXTURE_MIN_LOD, "maxlod": GL_TEXTURE_MAX_LOD}[k], float(v)))
        elif k == "swizzle" and len(v) == 4:
            for n, c in enumerate(v):
                ints[GL_TEXTURE_SWIZZLE_R + n] = GL_SWIZZLES[c]
        elif k == "func":
            ints[GL_TEXTURE_COMPARE_MODE] = GL_COMPARE_REF_TO_TEXTURE
            ints[GL_TEXTURE_COMPARE_FUNC] = GL_FUNCS[v]
        else:
            raise ValueError(text)
    return GL_TARGETS[target], TEXTURE_FORMATS[fmt], size, int(levels), sorted(ints.items()), floats


def give_texture(gl, spec, text):
    """The texture of one --texture, bound to the active unit: every level
    given with glTexImage2D/3D (glCompressedTexImage2D for blocks), all its
    texels zero, then its state. Returns what it is, in words."""
    target, (ifmt, fmt, ty), size, levels, ints, floats = spec
    faces = [GL_TEXTURE_CUBE_MAP_POSITIVE_X + f for f in range(6)] if target == GL_TEXTURE_CUBE_MAP else [target]
    for level in range(levels):
        w, h = (max(x >> level, 1) for x in size[:2])
        d = 1 if len(size) == 2 else size[2] if target == GL_TEXTURE_2D_ARRAY else max(size[2] >> level, 1)
        zeros = (C.c_ubyte * (16 * (w + 4) * (h + 4) * d))()
        for face in faces:
            if ty is None:
                blocks = ((w + 3) // 4) * ((h + 3) // 4) * d * fmt
                if len(size) == 2:
                    gl.glCompressedTexImage2D(face, level, ifmt, w, h, 0, blocks, zeros)
                else:
                    gl.glCompressedTexImage3D(face, level, ifmt, w, h, d, 0, blocks, zeros)
            elif len(size) == 2:
                gl.glTexImage2D(face, level, ifmt, w, h, 0, fmt, ty, zeros)
            else:
                gl.glTexImage3D(face, level, ifmt, w, h, d, 0, fmt, ty, zeros)
    for pname, value in ints:
        gl.glTexParameteri(target, pname, value)
    for pname, value in floats:
        gl.glTexParameterf(target, pname, C.c_float(value))
    return "the texture " + text


def parse_cube_filter(text):
    """`MIN,MAG,WRAP_S,WRAP_T` -> (min, mag, (wrap s, wrap t))."""
    mn, mg, ws, wt = text.split(",")
    if GL_FILTERS[mg] > 0x2601:
        raise ValueError(text)
    return GL_FILTERS[mn], GL_FILTERS[mg], (GL_WRAPS[ws], GL_WRAPS[wt])


def etc1_blocks(w, h):
    """The size and bytes of a w x h ETC1 level (8 bytes a 4x4 block, a counter in them)."""
    n = 8 * ((w + 3) // 4) * ((h + 3) // 4)
    return n, (C.c_ubyte * n)(*[k & 255 for k in range(n)])


def parse_constant_attrib(text):
    """`NAME=X,Y,Z,W` -> (NAME, (X, Y, Z, W))."""
    name, values = text.split("=")
    v = tuple(float(x) for x in values.split(","))
    if not name or len(v) != 4:
        raise ValueError(text)
    return name, v


def parse_attrib_bindings(text):
    """`a=1,b=1,c=0` as [(name, location)] in order (ValueError on a bad item)."""
    out = []
    for item in text.split(","):
        name, eq, loc = item.partition("=")
        if not eq or not re.fullmatch(r"[A-Za-z_]\w*", name) or not loc.isdigit():
            raise ValueError(item)
        out.append((name, int(loc)))
    return out


def attribute_locations(names, widths, bindings=None):
    """The location of each name: `bindings` ([(name, loc)]) as given, the
    others in declaration order at the lowest locations no bound attribute
    covers; `widths[name]` is the number of locations a name covers. With no
    bindings it is 0, w0, w0 + w1, ... (the numbering without the option)."""
    bound = dict(bindings or [])
    unknown = [n for n in bound if n not in names]
    if unknown:
        raise ValueError("not an attribute of the vertex shader: " + ", ".join(unknown))
    used = {l + k for n, l in bound.items() for k in range(widths[n])}
    locs, nxt = [], 0
    for n in names:
        if n in bound:
            locs.append(bound[n])
            continue
        if bindings:
            while any(nxt + k in used for k in range(widths[n])):
                nxt += 1
        locs.append(nxt)
        used |= {nxt + k for k in range(widths[n])}
        nxt += widths[n]
    return locs


def parse_stencil(text):
    """`FUNC,REF,VALUEMASK,FAIL,ZFAIL,ZPASS,WRITEMASK` as GL values
    (KeyError or ValueError on a bad item)."""
    w = text.split(",")
    if len(w) != 7:
        raise ValueError(text)
    return (GL_FUNCS[w[0]], int(w[1]), int(w[2]), GL_STENCIL_OPS[w[3]], GL_STENCIL_OPS[w[4]],
            GL_STENCIL_OPS[w[5]], int(w[6]))


def parse_indices(text):
    """`u16:0,1,2` as (GL type, bytes per index, [indices])."""
    ty, _, items = text.partition(":")
    size = {"u8": 1, "u16": 2, "u32": 4}[ty]
    idx = [int(x) for x in items.split(",")]
    if not idx or any(i < 0 for i in idx):
        raise ValueError(text)
    return {1: GL_UNSIGNED_BYTE, 2: GL_UNSIGNED_SHORT, 4: GL_UNSIGNED_INT}[size], size, idx


def option(args, name, default, parse):
    """The value of `--name V` in args (removed from it), parsed, or default."""
    if name not in args:
        return default
    i = args.index(name)
    value = parse(args[i + 1])
    del args[i:i + 2]
    return value


def main():
    args = sys.argv[1:]
    try:
        prim = option(args, "--prim", "triangles", str)
        width, height = option(args, "--size", (64, 64), lambda v: tuple(int(x) for x in v.split("x")))
        viewport = option(args, "--viewport", (0, 0, width, height), lambda v: tuple(int(x) for x in v.split(",")))
        near, far = option(args, "--depth-range", (0.0, 1.0), lambda v: tuple(float(x) for x in v.split(",")))
        second_clear = option(args, "--second-clear", None, str)
        second_clear_buffer = option(args, "--second-clear-buffer", None, int)
        second_clear_scissor = option(args, "--second-clear-scissor", None,
                                      lambda v: tuple(int(x) for x in v.split(",")))
        second_clear_mask = option(args, "--second-clear-mask", None,
                                   lambda v: tuple({"0": 0, "1": 1}[x] for x in v.split(",")))
        blend_func = option(args, "--blend-func", None, lambda v: tuple(BLEND_FACTORS[x] for x in v.split(",")))
        blend_equation = option(args, "--blend-equation", None,
                                lambda v: tuple(BLEND_EQUATIONS[x] for x in v.split(",")))
        mrt = option(args, "--mrt", 0, int)
        levels = option(args, "--levels", 1, int)
        samples = option(args, "--samples", 1, int)
        instances = option(args, "--instances", None, int)
        divisors = option(args, "--divisors", None, lambda v: [int(x) for x in v.split(",")])
        vertices = option(args, "--vertices", 6, int)
        first = option(args, "--first", 0, int)
        bindings = option(args, "--attrib-bindings", None, parse_attrib_bindings)
        blend_color = option(args, "--blend-color", (0.0, 0.0, 0.0, 0.0),
                             lambda v: tuple(float(x) for x in v.split(",")))
        depth_func = option(args, "--depth-func", GL_LESS, lambda v: GL_FUNCS[v])
        depth_mask = option(args, "--depth-mask", 1, lambda v: {"0": 0, "1": 1}[v])
        stencil = option(args, "--stencil", None, parse_stencil)
        stencil_back = option(args, "--stencil-back", None, parse_stencil)
        cull = option(args, "--cull", None, lambda v: {"front": GL_FRONT, "back": GL_BACK}[v])
        front_face = option(args, "--front-face", None, lambda v: {"cw": GL_CW, "ccw": GL_CCW}[v])
        polygon_offset = option(args, "--polygon-offset", None, lambda v: tuple(float(x) for x in v.split(",")))
        scissor = option(args, "--scissor", None, lambda v: tuple(int(x) for x in v.split(",")))
        color_mask = option(args, "--color-mask", None, lambda v: tuple({"0": 0, "1": 1}[x] for x in v.split(",")))
        line_width = option(args, "--line-width", None, float)
        indices = option(args, "--indices", None, parse_indices)
        element_offset = option(args, "--element-buffer", None, int)
        tex2d = option(args, "--tex2d", None, parse_tex2d)
        cube_filter = option(args, "--cube-filter", None, parse_cube_filter)
        clear_color = option(args, "--clear-color", (0.0, 0.0, 1.0, 1.0),
                             lambda v: tuple(float(x) for x in v.split(",")))
        colour_target = option(args, "--target", "rgba8", parse_target)
        textures = []
        while "--texture" in args:
            textures.append(option(args, "--texture", None, lambda v: (parse_texture(v), v)))
        constant = option(args, "--constant-attrib", None, parse_constant_attrib)
    except (ValueError, IndexError, KeyError):
        print(__doc__, file=sys.stderr)
        return 2
    # the ES 3.0 targets, one an attachment; `mrt` counts them as it does
    # its own RGBA8 ones
    targets = colour_target if isinstance(colour_target, list) else None
    if targets is not None:
        if mrt or samples > 1:
            print(__doc__, file=sys.stderr)
            return 2
        colour_target = "es3"
        mrt = len(targets) if len(targets) > 1 else 0
    struct_samplers = True
    if "--struct-samplers" in args:
        args.remove("--struct-samplers")
    set_uniforms = "--uniform-values" in args
    if set_uniforms:
        args.remove("--uniform-values")
    second = "--second-frame" in args
    if second:
        args.remove("--second-frame")
    interleaved = "--interleaved" in args
    if interleaved:
        args.remove("--interleaved")
    zs = "--depth-stencil" in args
    if zs:
        args.remove("--depth-stencil")
    occlusion = "--occlusion" in args
    if occlusion:
        args.remove("--occlusion")
    across = "--occlusion-across" in args
    if across:
        args.remove("--occlusion-across")
    etc1 = "--etc1" in args
    if etc1:
        args.remove("--etc1")
    clear_only = "--clear-only" in args
    if clear_only:
        args.remove("--clear-only")
    no_colour = "--no-colour" in args
    if no_colour:
        args.remove("--no-colour")
    if ((element_offset is not None and (indices is None or element_offset < 0
                                         or element_offset % indices[1]))
            or (no_colour and (not zs or mrt or samples > 1 or colour_target != "rgba8"))):
        print(__doc__, file=sys.stderr)
        return 2
    if ((polygon_offset is not None and len(polygon_offset) != 2) or (scissor is not None and len(scissor) != 4)
            or (color_mask is not None and len(color_mask) != 4)
            or (not zs and (stencil or stencil_back or depth_func != GL_LESS or depth_mask != 1))
            or vertices < 1 or first < 0 or (indices is not None and (first or max(indices[2]) >= max(6, vertices))) or (across and not second)
            or (colour_target != "rgba8" and targets is None and (mrt or samples > 1))
            or (colour_target == "xrgb8888" and zs)
            or (constant is not None and (interleaved or divisors is not None))):
        print(__doc__, file=sys.stderr)
        return 2
    if (second_clear not in (None, "colour", "depth", "stencil")
            or (second_clear in ("depth", "stencil") and not (second and zs))
            or (second_clear == "colour" and not second)
            or ((second_clear_scissor or second_clear_mask) and not second_clear and second_clear_buffer is None)
            or (second_clear_scissor is not None and len(second_clear_scissor) != 4)
            or (second_clear_mask is not None and len(second_clear_mask) != 4)):
        print(__doc__, file=sys.stderr)
        return 2
    if second_clear_buffer is not None and not (second and 0 <= second_clear_buffer < max(mrt, 1)):
        print(__doc__, file=sys.stderr)
        return 2
    if (len(args) != 3 or prim not in PRIMS or len(viewport) != 4 or len(clear_color) != 4
            or (blend_func is not None and len(blend_func) not in (2, 4)) or len(blend_color) != 4
            or (blend_equation is not None and (blend_func is None or len(blend_equation) not in (1, 2)))
            or not 0 <= mrt <= 8 or samples not in (1, 4) or (samples > 1 and (mrt or zs))):
        print(__doc__, file=sys.stderr)
        return 2
    libdir, vs_path, fs_path = args
    es3 = (bool(mrt) and targets is None) or is_es3(open(vs_path).read(), open(fs_path).read())
    if levels < 1 or (levels > 1 and not es3) or (interleaved and (es3 or divisors is not None)):
        print(__doc__, file=sys.stderr)
        return 2
    if bindings is not None and divisors is not None:
        print(__doc__, file=sys.stderr)
        return 2
    if divisors is not None:
        names = attributes_es3(open(vs_path).read()) if es3 else []
        sizes = attribute_sizes_es3(open(vs_path).read())
        if (not es3 or len(divisors) != len(names) or any(d < 0 for d in divisors)
                or any(sizes[n] is None for n in names)):
            print(__doc__, file=sys.stderr)
            return 2
    if instances is not None and instances < 1:
        print(__doc__, file=sys.stderr)
        return 2
    egl = C.CDLL(os.path.join(libdir, "libEGL.so.1"))
    gl = C.CDLL(os.path.join(libdir, "libGLESv2.so.2"))
    egl.eglGetProcAddress.restype = C.c_void_p
    egl.eglGetProcAddress.argtypes = [C.c_char_p]
    gpd = C.CFUNCTYPE(C.c_void_p, C.c_uint, C.c_void_p, C.c_void_p)(
        egl.eglGetProcAddress(b"eglGetPlatformDisplayEXT"))
    dpy = gpd(EGL_PLATFORM_SURFACELESS_MESA, EGL_DEFAULT_DISPLAY, None)
    egl.eglInitialize.argtypes = [C.c_void_p, C.c_void_p, C.c_void_p]
    if not dpy or not egl.eglInitialize(dpy, None, None):
        print("gl_ref: eglInitialize failed", file=sys.stderr)
        return 1
    egl.eglBindAPI(EGL_OPENGL_ES_API)
    attrs = (C.c_int * 3)(EGL_CONTEXT_CLIENT_VERSION, 3 if es3 or targets else 2, EGL_NONE)
    cfg, surface = C.c_void_p(), None
    pbuffer = samples > 1 or colour_target == "xrgb8888"
    if pbuffer:
        # gl_test's 4x config, or a one-sample R8G8B8 one without alpha,
        # and a pbuffer of the framebuffer's size
        egl.eglChooseConfig.argtypes = [C.c_void_p, C.c_void_p, C.c_void_p, C.c_int, C.c_void_p]
        egl.eglGetConfigAttrib.argtypes = [C.c_void_p, C.c_void_p, C.c_int, C.c_void_p]
        if samples > 1:
            cfg_attrs = (C.c_int * 11)(EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_SAMPLES, samples, EGL_RED_SIZE, 8,
                                       EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_NONE)
            n = C.c_int()
            if not egl.eglChooseConfig(dpy, cfg_attrs, C.byref(cfg), 1, C.byref(n)) or n.value != 1:
                print("gl_ref: no %dx pbuffer config" % samples, file=sys.stderr)
                return 1
        else:
            # eglChooseConfig sorts deeper colour first: take the first
            # config whose sizes are exactly 8, 8, 8, 0 and one sample
            cfg_attrs = (C.c_int * 15)(EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8,
                                       EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 0, EGL_SAMPLES, 0, EGL_NONE, 0, 0)
            configs = (C.c_void_p * 64)()
            n = C.c_int()
            egl.eglChooseConfig(dpy, cfg_attrs, configs, 64, C.byref(n))

            def size(c, a):
                v = C.c_int()
                egl.eglGetConfigAttrib(dpy, C.c_void_p(c), a, C.byref(v))
                return v.value

            exact = [c for c in configs[:n.value] if [size(c, a) for a in (EGL_RED_SIZE, EGL_GREEN_SIZE,
                     EGL_BLUE_SIZE, EGL_ALPHA_SIZE, EGL_DEPTH_SIZE, EGL_STENCIL_SIZE)] == [8, 8, 8, 0, 0, 0]]
            if not exact:
                print("gl_ref: no R8G8B8 pbuffer config without alpha", file=sys.stderr)
                return 1
            cfg = C.c_void_p(exact[0])
        egl.eglCreatePbufferSurface.restype = C.c_void_p
        egl.eglCreatePbufferSurface.argtypes = [C.c_void_p, C.c_void_p, C.c_void_p]
        surface = egl.eglCreatePbufferSurface(dpy, cfg, (C.c_int * 5)(EGL_WIDTH, width, EGL_HEIGHT, height, EGL_NONE))
        if not surface:
            print("gl_ref: no %dx%d pbuffer" % (width, height), file=sys.stderr)
            return 1
    egl.eglCreateContext.restype = C.c_void_p
    egl.eglCreateContext.argtypes = [C.c_void_p, C.c_void_p, C.c_void_p, C.c_void_p]
    ctx = egl.eglCreateContext(dpy, cfg, None, attrs)
    egl.eglMakeCurrent.argtypes = [C.c_void_p, C.c_void_p, C.c_void_p, C.c_void_p]
    if not ctx or not egl.eglMakeCurrent(dpy, surface, surface, ctx):
        print("gl_ref: no GLES %d context" % (3 if es3 else 2), file=sys.stderr)
        return 1
    gl.glGetString.restype = C.c_char_p
    print("gl_ref: renderer %s" % gl.glGetString(GL_RENDERER).decode())
    if samples > 1:
        print("gl_ref: a %dx%d pbuffer of %d samples" % (width, height, samples))
    elif pbuffer:
        print("gl_ref: a %dx%d R8G8B8 pbuffer" % (width, height))

    tex, fbo = C.c_uint(), C.c_uint()
    if colour_target == "rgb565":
        crb = C.c_uint()
        gl.glGenRenderbuffers(1, C.byref(crb))
        gl.glBindRenderbuffer(GL_RENDERBUFFER, crb)
        gl.glRenderbufferStorage(GL_RENDERBUFFER, GL_RGB565, width, height)
        gl.glGenFramebuffers(1, C.byref(fbo))
        gl.glBindFramebuffer(GL_FRAMEBUFFER, fbo)
        gl.glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, crb)
        print("gl_ref: a %dx%d RGB565 renderbuffer" % (width, height))
    elif targets is not None:
        gl.glGenFramebuffers(1, C.byref(fbo))
        gl.glBindFramebuffer(GL_FRAMEBUFFER, fbo)
        for i, name in enumerate(targets):
            if name == "none":
                continue
            ti = C.c_uint()
            ifmt, fmt, gty = ES3_TARGETS[name]
            gl.glGenTextures(1, C.byref(ti))
            gl.glBindTexture(GL_TEXTURE_2D, ti)
            gl.glTexImage2D(GL_TEXTURE_2D, 0, ifmt, width, height, 0, fmt, gty, None)
            gl.glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST)
            gl.glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST)
            gl.glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i, GL_TEXTURE_2D, ti, 0)
        if len(targets) > 1:
            gl.glDrawBuffers(len(targets), (C.c_uint * len(targets))(
                *[0 if n == "none" else GL_COLOR_ATTACHMENT0 + i for i, n in enumerate(targets)]))
        print("gl_ref: %dx%d textures of %s" % (width, height, ", ".join(targets)))
    elif no_colour:
        # the depth/stencil renderbuffer below alone
        gl.glGenFramebuffers(1, C.byref(fbo))
        gl.glBindFramebuffer(GL_FRAMEBUFFER, fbo)
        print("gl_ref: no colour attachment")
    elif not pbuffer:
        # a pbuffer run draws into the pbuffer, the default framebuffer
        gl.glGenTextures(1, C.byref(tex))
        gl.glBindTexture(GL_TEXTURE_2D, tex)
        gl.glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, width, height, 0, GL_RGBA, GL_UNSIGNED_BYTE, None)
        gl.glGenFramebuffers(1, C.byref(fbo))
        gl.glBindFramebuffer(GL_FRAMEBUFFER, fbo)
        gl.glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0)
    if mrt and targets is None:
        # attachment 0 is the texture above; the others are alike
        for i in range(1, mrt):
            ti = C.c_uint()
            gl.glGenTextures(1, C.byref(ti))
            gl.glBindTexture(GL_TEXTURE_2D, ti)
            gl.glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, width, height, 0, GL_RGBA, GL_UNSIGNED_BYTE, None)
            gl.glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i, GL_TEXTURE_2D, ti, 0)
        bufs = (C.c_uint * mrt)(*[GL_COLOR_ATTACHMENT0 + i for i in range(mrt)])
        gl.glDrawBuffers(mrt, bufs)
    if zs:
        rb = C.c_uint()
        gl.glGenRenderbuffers(1, C.byref(rb))
        gl.glBindRenderbuffer(GL_RENDERBUFFER, rb)
        gl.glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8_OES, width, height)
        gl.glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb)
        gl.glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb)
    integer = [n for n in targets or [] if n.endswith("i")]

    def clear_buffer(i):
        """glClearBuffer* of draw buffer i alone, by its target's type."""
        name = targets[i] if targets else "rgba8"
        if name.endswith("ui"):
            gl.glClearBufferuiv(GL_COLOR, i, (C.c_uint * 4)(*UINT_CLEAR))
        elif name.endswith("i"):
            gl.glClearBufferiv(GL_COLOR, i, (C.c_int * 4)(*INT_CLEAR))
        elif name != "none":
            gl.glClearBufferfv(GL_COLOR, i, (C.c_float * 4)(0.25, 0.5, 0.75, 1.0))

    def clear(bits):
        """glClear, an integer target's colour with glClearBuffer*."""
        if bits & GL_COLOR_BUFFER_BIT and integer:
            for i in range(len(targets)):
                clear_buffer(i)
            bits &= ~GL_COLOR_BUFFER_BIT
        if bits:
            gl.glClear(bits)

    if gl.glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE:
        print("gl_ref: framebuffer incomplete", file=sys.stderr)
        return 1

    def shader(kind, path):
        src = open(path, "rb").read()
        sh = gl.glCreateShader(kind)
        p = C.c_char_p(src)
        gl.glShaderSource(sh, 1, C.byref(p), None)
        gl.glCompileShader(sh)
        ok = C.c_int()
        gl.glGetShaderiv(sh, GL_COMPILE_STATUS, C.byref(ok))
        if not ok.value:
            log = C.create_string_buffer(4096)
            gl.glGetShaderInfoLog(sh, 4096, None, log)
            raise SystemExit("gl_ref: %s does not compile: %s" % (path, log.value.decode()))
        return sh

    prog = gl.glCreateProgram()
    gl.glAttachShader(prog, shader(GL_VERTEX_SHADER, vs_path))
    gl.glAttachShader(prog, shader(GL_FRAGMENT_SHADER, fs_path))
    names = (attributes_es3 if es3 else attributes)(open(vs_path).read())
    cols = attribute_columns(open(vs_path).read())
    widths = {n: cols.get(n, (1, 4))[0] for n in names}
    try:
        locs = attribute_locations(names, widths, bindings)
    except ValueError as e:
        print("gl_ref: --attrib-bindings: %s" % e, file=sys.stderr)
        return 2
    nloc = max((l + widths[n] for l, n in zip(locs, names)), default=0)
    for i, n in zip(locs, names):
        gl.glBindAttribLocation(prog, i, n.encode())
    gl.glLinkProgram(prog)
    ok = C.c_int()
    gl.glGetProgramiv(prog, GL_LINK_STATUS, C.byref(ok))
    if not ok.value:
        log = C.create_string_buffer(4096)
        gl.glGetProgramInfoLog(prog, 4096, None, log)
        raise SystemExit("gl_ref: link failed: %s" % log.value.decode())
    gl.glUseProgram(prog)
    gl.glGetUniformLocation.argtypes = [C.c_uint, C.c_char_p]
    samplers = sampler_leaves(open(vs_path).read(), open(fs_path).read(), struct_samplers)
    for unit, (name, ty) in enumerate(samplers):
        t = C.c_uint()
        gl.glActiveTexture(GL_TEXTURE0 + unit)
        gl.glGenTextures(1, C.byref(t))
        if unit < len(textures):
            spec, text = textures[unit]
            gl.glBindTexture(spec[0], t)
            what = give_texture(gl, spec, text)
            gl.glUniform1i(gl.glGetUniformLocation(prog, name.encode()), unit)
            err = gl.glGetError()
            if err:
                raise SystemExit("gl_ref: --texture %s: GL error 0x%x" % (text, err))
            print("gl_ref: %s %s at unit %d: %s" % (ty, name, unit, what))
            continue
        if ty == "samplerCube":
            # gl_test case 113's cube: 16x16 RGBA8, five levels, every face
            # (the trace's texture descriptor and planes are the cube's)
            target = GL_TEXTURE_CUBE_MAP
            gl.glBindTexture(target, t)
            for level in range(5):
                n = 16 >> level
                texels = (C.c_ubyte * (4 * n * n))(*([255, 0, 0, 255] * (n * n)))
                for face in range(6):
                    if etc1:
                        gl.glCompressedTexImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + face, level, GL_ETC1_RGB8_OES, n, n,
                                                  0, *etc1_blocks(n, n))
                    else:
                        gl.glTexImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + face, level, GL_RGBA, n, n, 0, GL_RGBA,
                                        GL_UNSIGNED_BYTE, texels)
            min_filter = GL_NEAREST_MIPMAP_NEAREST
            what = "a 16x16 %s cube map of 5 levels" % ("ETC1" if etc1 else "RGBA8")
        elif ty in ("sampler3D", "sampler2DArray"):
            # gl_test case 48's volume (4x4x5, GL_LINEAR), case 46's array (8x8x3,
            # GL_NEAREST) or, with --levels, case 206's chains (16x16, three levels)
            vol = ty == "sampler3D"
            target = GL_TEXTURE_3D if vol else GL_TEXTURE_2D_ARRAY
            gl.glBindTexture(target, t)
            for level in range(levels):
                if levels > 1:
                    side, depth = 16 >> level, (max(4 >> level, 1) if vol else 2)
                else:
                    side, depth = (4, 5) if vol else (8, 3)
                texels = (C.c_ubyte * (4 * side * side * depth))(*([255, 0, 0, 255] * (side * side * depth)))
                gl.glTexImage3D(target, level, GL_RGBA8, side, side, depth, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels)
            if levels > 1:
                gl.glTexParameteri(target, GL_TEXTURE_MAX_LEVEL, levels - 1)
                min_filter = GL_NEAREST_MIPMAP_NEAREST
            else:
                min_filter = GL_LINEAR if vol else GL_NEAREST
            mag_filter = GL_LINEAR if vol and levels == 1 else GL_NEAREST
            gl.glTexParameteri(target, GL_TEXTURE_WRAP_R, GL_CLAMP_TO_EDGE)
            what = "a %s of %d level%s" % ("4x4x5 RGBA8 volume" if vol and levels == 1 else
                                            "8x8x3 RGBA8 array" if levels == 1 else
                                            "16x16 RGBA8 " + ("volume" if vol else "array"),
                                            levels, "" if levels == 1 else "s")
        elif ty in INT_SAMPLERS:
            # an RGBA8UI / RGBA8I 2x2 texture (nearest: integer formats allow no other filter)
            target = GL_TEXTURE_2D
            gl.glBindTexture(target, t)
            ifmt, fmt, gty = INT_SAMPLERS[ty]
            texels = (C.c_ubyte * 16)(*([1, 2, 3, 4] * 4))
            gl.glTexImage2D(target, 0, ifmt, 2, 2, 0, fmt, gty, texels)
            min_filter = GL_NEAREST
            what = "a 2x2 %s texture" % ("RGBA8UI" if ty == "usampler2D" else "RGBA8I")
        elif ty == "sampler2DShadow":
            # gl_test case 218's depth texture (4x4 DEPTH_COMPONENT32F) compared
            # against the reference (ES 3 path): u_near with GL_LESS and
            # GL_NEAREST, u_lin with GL_GEQUAL and GL_LINEAR, which the
            # samplers' descriptors show (Compare Function, filters). The
            # program's bytes do not depend on it (st_program.c:1239 lowers
            # the compare for ARB programs only); the units the two samplers
            # take do.
            target = GL_TEXTURE_2D
            gl.glBindTexture(target, t)
            depth = (C.c_float * 16)(*[(1 + (x * 7 + y * 5) % 16) / 17.0 for y in range(4) for x in range(4)])
            gl.glTexImage2D(target, 0, GL_DEPTH_COMPONENT32F, 4, 4, 0, GL_DEPTH_COMPONENT, GL_FLOAT, depth)
            first = not any(t2 == ty for _, t2 in samplers[:unit])
            func, min_filter = (GL_LESS, GL_NEAREST) if first else (GL_GEQUAL, GL_LINEAR)
            gl.glTexParameteri(target, GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE)
            gl.glTexParameteri(target, GL_TEXTURE_COMPARE_FUNC, func)
            mag_filter = min_filter
            what = "a 4x4 DEPTH_COMPONENT32F texture compared with %s, %s" % (
                ("GL_LESS", "nearest") if first else ("GL_GEQUAL", "linear"))
        elif etc1 and not es3:
            target = GL_TEXTURE_2D
            gl.glBindTexture(target, t)
            (tw, th), tlevels, min_filter, mag_filter, wrap = tex2d or (
                (2, 2), 1, GL_NEAREST, GL_NEAREST, (GL_CLAMP_TO_EDGE, GL_CLAMP_TO_EDGE))
            for level in range(tlevels):
                lw, lh = max(tw >> level, 1), max(th >> level, 1)
                gl.glCompressedTexImage2D(target, level, GL_ETC1_RGB8_OES, lw, lh, 0, *etc1_blocks(lw, lh))
            what = "a %dx%d ETC1 texture of %d level%s" % (tw, th, tlevels, "" if tlevels == 1 else "s")
        elif tex2d is not None and not es3:
            target = GL_TEXTURE_2D
            gl.glBindTexture(target, t)
            (tw, th), tlevels, min_filter, mag_filter, wrap = tex2d
            for level in range(tlevels):
                lw, lh = max(tw >> level, 1), max(th >> level, 1)
                texels = (C.c_ubyte * (4 * lw * lh))(*([255, 0, 0, 255] * (lw * lh)))
                gl.glTexImage2D(target, level, GL_RGBA, lw, lh, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels)
            what = "a %dx%d RGBA8 texture of %d level%s" % (tw, th, tlevels, "" if tlevels == 1 else "s")
        else:
            target = GL_TEXTURE_2D
            gl.glBindTexture(target, t)
            texels = (C.c_ubyte * 16)(*([255, 0, 0, 255] * 4))
            gl.glTexImage2D(target, 0, GL_RGBA, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, texels)
            min_filter = GL_NEAREST
            what = "a 2x2 RGBA8 texture"
        tex_wrap = (GL_CLAMP_TO_EDGE, GL_CLAMP_TO_EDGE)
        if tex2d is not None and not es3 and ty == "sampler2D":
            tex_wrap = tex2d[4]
        elif cube_filter is not None and not es3 and ty == "samplerCube":
            min_filter, mag_filter, tex_wrap = cube_filter
        elif ty not in ("sampler3D", "sampler2DArray", "sampler2DShadow"):
            mag_filter = GL_NEAREST
        for pname, value in ((GL_TEXTURE_MIN_FILTER, min_filter), (GL_TEXTURE_MAG_FILTER, mag_filter),
                             (GL_TEXTURE_WRAP_S, tex_wrap[0]), (GL_TEXTURE_WRAP_T, tex_wrap[1])):
            gl.glTexParameteri(target, pname, value)
        gl.glUniform1i(gl.glGetUniformLocation(prog, name.encode()), unit)
        print("gl_ref: %s %s at unit %d: %s" % (ty, name, unit, what))
    gl.glActiveTexture(GL_TEXTURE0)
    if set_uniforms:
        for name, ty, floats, values in uniform_settings(open(vs_path).read(), open(fs_path).read(), struct_samplers):
            n = len(values)
            loc = gl.glGetUniformLocation(prog, name.encode())
            if not floats:
                vals = (C.c_int * n)(*values)
                getattr(gl, ("glUniform%duiv" if ty in ("uint", "uvec2", "uvec3", "uvec4") else "glUniform%div")
                        % n)(loc, 1, vals)
                print("gl_ref: uniform %s %s at %d = %s" % (ty, name, loc, " ".join("%d" % v for v in vals)))
                continue
            vals = (C.c_float * n)(*values)
            if ty.startswith("mat"):
                size = ty[3:] if ty[3] != ty[-1] else ty[3]
                getattr(gl, "glUniformMatrix%sfv" % size)(loc, 1, 0, vals)
            else:
                getattr(gl, "glUniform%dfv" % n)(loc, 1, vals)
            print("gl_ref: uniform %s %s at %d = %s" % (ty, name, loc, " ".join("%g" % v for v in vals)))
    held = max(6, first + vertices)
    zeros = (C.c_float * (held * 16))()
    if element_offset is not None:
        _, isize, idx = indices
        data = bytes([0xff] * element_offset) + b"".join(i.to_bytes(isize, sys.byteorder) for i in idx)
        ebo = C.c_uint()
        gl.glGenBuffers(1, C.byref(ebo))
        gl.glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ebo)
        gl.glBufferData(C.c_int(GL_ELEMENT_ARRAY_BUFFER), C.c_long(len(data)),
                        (C.c_ubyte * len(data))(*data), 0x88E4)
        print("gl_ref: an element buffer of %d bytes, the indices from byte %d" % (len(data), element_offset))
    if interleaved:
        # one interleaved VBO: per vertex the attributes' floats in order
        sizes = [cols[n] for n in names]
        stride = 4 * sum(c * r for c, r in sizes)
        vbo = C.c_uint()
        gl.glGenBuffers(1, C.byref(vbo))
        gl.glBindBuffer(0x8892, vbo)
        gl.glBufferData(C.c_int(0x8892), C.c_long(held * stride), (C.c_ubyte * (held * stride))(), 0x88E4)
        off = 0
        for i, (c, r) in zip(locs, sizes):
            for k in range(c):
                gl.glVertexAttribPointer(C.c_uint(i + k), C.c_int(r), GL_FLOAT, 0, C.c_int(stride),
                                         C.c_void_p(off))
                gl.glEnableVertexAttribArray(i + k)
                off += 4 * r
    elif divisors is not None:
        # gl_test cases 47/141: per-vertex and per-instance interleaved buffers
        sizes = attribute_sizes_es3(open(vs_path).read())
        n_inst = instances or 1
        vstride, istride, records, places = instance_layout([sizes[n] for n in names], divisors, n_inst)
        vbos = (C.c_uint * 2)()
        gl.glGenBuffers(2, vbos)
        for b, size in ((0, held * vstride), (1, records * istride)):
            if size:
                gl.glBindBuffer(0x8892, vbos[b])
                gl.glBufferData(C.c_int(0x8892), C.c_long(size), (C.c_ubyte * size)(), 0x88E4)
        for i, (n, d, (b, off)) in enumerate(zip(names, divisors, places)):
            gl.glBindBuffer(0x8892, vbos[b])
            gl.glVertexAttribPointer(C.c_uint(i), C.c_int(sizes[n]), GL_FLOAT, 0,
                                     C.c_int(istride if b else vstride), C.c_void_p(off))
            gl.glEnableVertexAttribArray(i)
            gl.glVertexAttribDivisor(i, d)
        gl.glBindBuffer(0x8892, 0)
        print("gl_ref: %d instances, divisors %s; vertex buffer %d bytes stride %d, instance buffer %d bytes"
              " stride %d" % (n_inst, ",".join(map(str, divisors)), held * vstride, vstride, records * istride,
                              istride))
    else:
        const_loc = None
        if constant is not None:
            if constant[0] not in names:
                print("gl_ref: --constant-attrib: not an attribute of the vertex shader: " + constant[0],
                      file=sys.stderr)
                return 2
            const_loc = locs[names.index(constant[0])]
        integers = attribute_integers_es3(open(vs_path).read()) if es3 else {}
        integers = {locs[names.index(n)]: t for n, t in integers.items() if n in names}
        for i in range(nloc):
            if i == const_loc:
                gl.glVertexAttrib4f(i, *(C.c_float(v) for v in constant[1]))
                print("gl_ref: attribute %s at %d constant %s" % (
                    constant[0], i, " ".join("%g" % v for v in constant[1])))
                continue
            if i in integers:
                gl.glVertexAttribIPointer(i, 4, integers[i], 0, zeros)
            else:
                gl.glVertexAttribPointer(i, 4, GL_FLOAT, 0, 0, zeros)
            gl.glEnableVertexAttribArray(i)
    gl.glViewport(*viewport)
    gl.glDepthRangef(C.c_float(near), C.c_float(far))
    gl.glClearColor(*(C.c_float(c) for c in clear_color))
    if zs:
        gl.glEnable(GL_DEPTH_TEST)
        gl.glDepthFunc(GL_LESS)
        gl.glEnable(GL_STENCIL_TEST)
        gl.glStencilFunc(GL_ALWAYS, 1, 0xFF)
        gl.glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE)
    clear(GL_COLOR_BUFFER_BIT | (GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT if zs else 0))
    if zs:
        # after the clear, which the depth and stencil write masks would cut
        gl.glDepthFunc(depth_func)
        gl.glDepthMask(depth_mask)
        for faces, st in ((0x0408, stencil), (GL_BACK, stencil_back)):  # GL_FRONT_AND_BACK, GL_BACK
            if st is not None:
                func, ref, vmask, sfail, zfail, zpass, wmask = st
                gl.glStencilFuncSeparate(faces, func, ref, vmask)
                gl.glStencilOpSeparate(faces, sfail, zfail, zpass)
                gl.glStencilMaskSeparate(faces, wmask)
    if blend_func is not None:
        gl.glEnable(GL_BLEND)
        gl.glBlendColor(*[C.c_float(c) for c in blend_color])
        if len(blend_func) == 4:
            gl.glBlendFuncSeparate(*blend_func)
        else:
            gl.glBlendFunc(*blend_func)
        if blend_equation is not None and len(blend_equation) == 2:
            gl.glBlendEquationSeparate(*blend_equation)
        elif blend_equation is not None:
            gl.glBlendEquation(*blend_equation)
    if cull is not None:
        gl.glEnable(GL_CULL_FACE)
        gl.glCullFace(cull)
    if front_face is not None:
        gl.glFrontFace(front_face)
    if polygon_offset is not None:
        gl.glEnable(GL_POLYGON_OFFSET_FILL)
        gl.glPolygonOffset(C.c_float(polygon_offset[0]), C.c_float(polygon_offset[1]))
    if scissor is not None:
        gl.glEnable(GL_SCISSOR_TEST)
        gl.glScissor(*scissor)
    if color_mask is not None:
        gl.glColorMask(*color_mask)
    if line_width is not None:
        gl.glLineWidth(C.c_float(line_width))
    query = None
    if occlusion or across:
        proc = egl.eglGetProcAddress
        gen = C.CFUNCTYPE(None, C.c_int, C.c_void_p)(proc(b"glGenQueriesEXT"))
        begin = C.CFUNCTYPE(None, C.c_uint, C.c_uint)(proc(b"glBeginQueryEXT"))
        end = C.CFUNCTYPE(None, C.c_uint)(proc(b"glEndQueryEXT"))
        query = C.c_uint()
        gen(1, C.byref(query))

    def elements(*a):
        if instances is None:
            gl.glDrawElements(*a)
        else:
            gl.glDrawElementsInstanced(*a, instances)

    def draw():
        if occlusion:
            begin(GL_ANY_SAMPLES_PASSED_EXT, query)
        if indices is not None and element_offset is not None:
            ty, size, idx = indices
            elements(PRIMS[prim], len(idx), ty, C.c_void_p(element_offset))
        elif indices is not None:
            ty, size, idx = indices
            arr = {1: C.c_uint8, 2: C.c_uint16, 4: C.c_uint32}[size] * len(idx)
            elements(PRIMS[prim], len(idx), ty, arr(*idx))
        elif instances is None and divisors is None:
            gl.glDrawArrays(PRIMS[prim], first, vertices)
        else:
            gl.glDrawArraysInstanced(PRIMS[prim], first, vertices, instances or 1)
        if occlusion:
            end(GL_ANY_SAMPLES_PASSED_EXT)
    if across:
        begin(GL_ANY_SAMPLES_PASSED_EXT, query)
    if not clear_only:
        draw()
    gl.glFlush()
    if second:
        if second_clear or second_clear_buffer is not None:
            if second_clear_scissor is not None:
                gl.glEnable(GL_SCISSOR_TEST)
                gl.glScissor(*second_clear_scissor)
            if second_clear_mask is not None:
                gl.glColorMask(*second_clear_mask)
            if second_clear:
                clear({"colour": GL_COLOR_BUFFER_BIT, "depth": GL_DEPTH_BUFFER_BIT,
                       "stencil": GL_STENCIL_BUFFER_BIT}[second_clear])
            if second_clear_buffer is not None:
                clear_buffer(second_clear_buffer)
            # the draw's own scissor and colour mask again
            if second_clear_scissor is not None:
                if scissor is None:
                    gl.glDisable(GL_SCISSOR_TEST)
                else:
                    gl.glScissor(*scissor)
            if second_clear_mask is not None:
                gl.glColorMask(*(color_mask or (1, 1, 1, 1)))
        draw()
        if across:
            end(GL_ANY_SAMPLES_PASSED_EXT)
        gl.glFlush()
    err = gl.glGetError()
    print("gl_ref: attributes %s, framebuffer %dx%d, viewport %s, depth range %g,%g, glGetError 0x%x"
          % (" ".join(names) or "(none)", width, height, ",".join(map(str, viewport)), near, far, err))
    return 0 if err == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
